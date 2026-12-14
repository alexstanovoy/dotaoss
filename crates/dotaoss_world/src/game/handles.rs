//! The names each side knows the entities it is told of by.
//!
//! The simulation names an entity by a slot of one allocator the whole world
//! shares and that slot's generation. Slots are reused and generations bumped
//! whenever anything anywhere comes or goes, so those numbers on the wire
//! would let a side count what the other side spawned out of its sight: a
//! missile, a raze, a ward. A side is told its own names instead. A name is
//! given the first time the side is told of an entity, counts up from zero,
//! is never given again and says nothing of the slot. Of the entities a side
//! is first told of on one tick, those the match was set up with (the map's
//! buildings, the heroes and couriers of the picks) are named first, in slot
//! order: that order is the setup's, the same in every match of it. The rest
//! are named in an order drawn from a hidden stream of the side's own, so not
//! even their order follows the slots. A view of everything keeps the
//! simulation's handles.
//!
//! A hero must not be told apart from its illusions. When an illusion of a
//! hero is made, the other side's names for the hero and for its illusions
//! made before stop naming anything, and the next telling names them all
//! afresh in one batch; a hero with illusions standing is never named in the
//! setup's order. When the last of them is gone, the hero is named afresh
//! once more, so the name its side's seat is told again for it says nothing
//! of which body it was.

use std::collections::BTreeMap;

use dotaoss_core::rules::TICKS_PER_SECOND;
use dotaoss_proto::{EntityId, EventKind, Order, SlotOrder, Team, WorldView};

use crate::game::{MatchConfig, Stream, World};

/// The generation of every name. The simulation's handles never have
/// generation zero, so a name is never mistaken for one.
const NAME_GENERATION: u32 = 0;

/// What a name a side was never given stands for: generation zero, so no
/// entity, and every order naming it is refused as one naming the unseen.
const NOBODY: EntityId = EntityId {
    idx: u32::MAX,
    generation: 0,
};

/// Ticks a name outlives both its entity and the last time its side was told
/// of it: an event may still name a unit that died while its missile flew.
const KEPT_TICKS: u32 = 30 * TICKS_PER_SECOND;

/// How often names past their keep are let go.
const SWEEP_TICKS: u32 = 64;

/// The names of every side that has seats.
#[derive(Clone, Debug)]
pub struct Handles {
    sides: [Names; 2],
    /// Slots below this hold, in their first generation, what the match was
    /// set up with.
    founding: u32,
    /// Every hero with illusions of it standing, as of the tick last told:
    /// its side, its handle, the handles of its illusions, and the tick the
    /// newest of them was made.
    disguised: Vec<Disguise>,
    /// The tick `disguised` was learned on.
    disguised_at: Option<u32>,
}

/// A hero with illusions of it standing or disguised by Mischief.
#[derive(Clone, Debug)]
struct Disguise {
    team: Team,
    hero: EntityId,
    illusions: Vec<EntityId>,
    newest: u32,
    mischief: bool,
}

/// One side's names.
#[derive(Clone, Debug)]
struct Names {
    team: Team,
    /// The name of every simulation handle the side was told of, kept until
    /// its entity is gone and [`KEPT_TICKS`] passed without telling.
    given: BTreeMap<EntityId, Given>,
    /// The simulation handle behind every name in `given`.
    behind: BTreeMap<u32, EntityId>,
    next: u32,
    /// Orders the names first given on one tick.
    order: Stream,
    /// Handles to name on the tick being told; empty between calls.
    fresh: Vec<EntityId>,
    /// The other side's heroes that were masked when the side was last told a view.
    masked: Vec<MaskedHero>,
    /// Visible disguising illusions per opposing hero as of the tick last told.
    visible_disguise_illusions: Vec<(EntityId, Vec<EntityId>)>,
}

#[derive(Clone, Copy, Debug)]
struct MaskedHero {
    hero: EntityId,
    /// Whether the viewer was shown at least one disguising illusion of this hero.
    illusion_exposed: bool,
    /// Whether the viewer was shown this hero while Mischief disguised it.
    mischief_exposed: bool,
}

#[derive(Clone, Copy, Debug)]
struct Given {
    name: u32,
    /// The tick the name was given.
    named: u32,
    /// The last tick the side was told of it.
    told: u32,
}

impl Handles {
    /// No names given yet, for a match whose world is as it was set up,
    /// before its first tick.
    pub fn new(cfg: &MatchConfig, world: &World) -> Handles {
        let rng = cfg.rng();
        let side = |team| Names {
            team,
            given: BTreeMap::new(),
            behind: BTreeMap::new(),
            next: 0,
            order: rng.for_handles(team),
            fresh: Vec::new(),
            masked: Vec::new(),
            visible_disguise_illusions: Vec::new(),
        };
        let founding = world
            .entities
            .iter()
            .map(|entity| entity.index().0 + 1)
            .max();
        Handles {
            sides: [side(Team::Radiant), side(Team::Dire)],
            founding: founding.unwrap_or(0),
            disguised: Vec::new(),
            disguised_at: None,
        }
    }

    fn side(&self, team: Team) -> Option<&Names> {
        self.sides.iter().find(|side| side.team == team)
    }

    /// Snapshot of each side's alias projector counters `(team, next_handle, known_handles, disguised_heroes)`.
    pub(crate) fn side_snapshots(&self) -> [(Team, u32, usize, usize); 2] {
        [
            (
                self.sides[0].team,
                self.sides[0].next,
                self.sides[0].given.len(),
                self.sides[0].masked.len(),
            ),
            (
                self.sides[1].team,
                self.sides[1].next,
                self.sides[1].given.len(),
                self.sides[1].masked.len(),
            ),
        ]
    }

    /// Puts a side's names into a view through its eyes, sorted again by
    /// them. A view of everything is left as it is.
    pub fn tell_view(&mut self, world: &World, view: &mut WorldView) {
        if view.viewer.is_some() {
            self.learn_disguises(world);
        }
        self.tell_view_as_learned(world, view);
    }

    /// Learns which heroes `world` shows disguised, for every side told of its tick:
    /// what disguises a hero is the world's, the same whichever side is told.
    pub fn learn_disguises(&mut self, world: &World) {
        disguises_into(world, &mut self.disguised);
        self.disguised_at = Some(world.tick);
    }

    /// [`Handles::tell_view`] with the disguises [`Handles::learn_disguises`] learned
    /// of the same world, left as it was since.
    pub(crate) fn tell_view_as_learned(&mut self, world: &World, view: &mut WorldView) {
        let Some(viewer) = view.viewer else {
            return;
        };
        assert_eq!(
            self.disguised_at,
            Some(world.tick),
            "a view is told with the disguises of its own tick"
        );
        let (founding, disguised) = (self.founding, &self.disguised);
        let Some(side) = self.sides.iter_mut().find(|side| side.team == viewer) else {
            return;
        };
        if view.tick.is_multiple_of(SWEEP_TICKS) {
            side.sweep(world, view.tick);
        }
        side.unmask(world, disguised);
        side.rename(view.tick, founding, |visit| view.visit_ids(visit));
        view.canonicalize_after_rename();
    }

    /// Puts a side's names into the events it is told of on a tick, after
    /// the view of that tick.
    pub fn tell_events(&mut self, team: Team, tick: u32, events: &mut [EventKind]) {
        let founding = self.founding;
        if let Some(side) = self.sides.iter_mut().find(|side| side.team == team) {
            side.rename(tick, founding, |visit| {
                events.iter_mut().for_each(|e| e.visit_ids(visit))
            });
        }
    }

    /// Puts a side's names into the orders it is told of on a tick, after
    /// the view of that tick.
    pub fn tell_orders(&mut self, team: Team, tick: u32, orders: &mut [SlotOrder]) {
        let founding = self.founding;
        if let Some(side) = self.sides.iter_mut().find(|side| side.team == team) {
            side.rename(tick, founding, |visit| {
                orders.iter_mut().for_each(|given| given.visit_ids(visit))
            });
        }
    }

    /// The visible disguising illusions a side is told of standing for the hero behind a
    /// [`EventKind::LevelUp`] of the other side's, as of the tick last
    /// told: none for a hero without visible disguising illusions or of the side's own.
    pub fn illusions_of(&self, team: Team, hero: EntityId) -> &[EntityId] {
        self.side(team)
            .and_then(|side| {
                side.visible_disguise_illusions
                    .iter()
                    .find(|(h, _)| *h == hero)
                    .map(|(_, illusions)| illusions.as_slice())
            })
            .unwrap_or(&[])
    }

    /// Whether `hero` is an opposing hero disguised by Mischief as of the tick last told.
    pub fn is_mischief_from(&self, team: Team, hero: EntityId) -> bool {
        self.disguised
            .iter()
            .any(|disguise| disguise.hero == hero && disguise.team != team && disguise.mischief)
    }

    /// Whether `hero` is an opposing hero with standing illusions or an active
    /// Mischief disguise as of the tick last told.
    pub fn is_disguised_from(&self, team: Team, hero: EntityId) -> bool {
        self.disguised.iter().any(|disguise| {
            disguise.hero == hero
                && disguise.team != team
                && (!disguise.illusions.is_empty() || disguise.mischief)
        })
    }

    /// Whether `id` is either an opposing disguised hero or one of its standing
    /// illusions as of the tick last told.
    pub fn is_disguise_body(&self, team: Team, id: EntityId) -> bool {
        self.disguised.iter().any(|disguise| {
            disguise.team != team
                && (!disguise.illusions.is_empty() || disguise.mischief)
                && (disguise.hero == id || disguise.illusions.contains(&id))
        })
    }

    /// An order a seat of a side gave, in the simulation's handles. A name
    /// the side was never given, or no longer holds, names nothing.
    pub fn heard(
        &self,
        team: Team,
        mut unit: Option<EntityId>,
        mut order: Order,
    ) -> (Option<EntityId>, Order) {
        let Some(side) = self.side(team) else {
            return (unit, order);
        };
        let mut behind = |id: &mut EntityId| *id = side.behind(*id);
        unit.iter_mut().for_each(&mut behind);
        order.visit_ids(&mut behind);
        (unit, order)
    }

    /// A line a seat of a side said, in the simulation's handles: a name the
    /// side was never given, or no longer holds, names nothing.
    pub fn heard_line(&self, team: Team, line: &mut dotaoss_proto::Line) {
        if let Some(side) = self.side(team) {
            line.visit_ids(&mut |id: &mut EntityId| *id = side.behind(*id));
        }
    }

    /// The name a side was given for an entity, if it was told of it.
    pub fn name_of(&self, team: Team, entity: EntityId) -> Option<EntityId> {
        let given = self.side(team)?.given.get(&entity)?;
        Some(name(given.name))
    }
}

impl Names {
    /// Names every handle `visit` walks, giving a name to each the side is
    /// told of for the first time; see the module documentation for their
    /// order. Slots below `founding` hold, in generation one, what the match
    /// was set up with.
    fn rename(
        &mut self,
        tick: u32,
        founding: u32,
        mut visit: impl FnMut(&mut dyn FnMut(&mut EntityId)),
    ) {
        visit(&mut |id: &mut EntityId| {
            if !self.given.contains_key(id) {
                self.fresh.push(*id);
            }
        });
        let masked = &self.masked;
        let set_up = |id: &EntityId| {
            id.idx < founding
                && id.generation == 1
                && masked
                    .iter()
                    .all(|m| m.hero != *id || (!m.illusion_exposed && !m.mischief_exposed))
        };
        self.fresh.sort_unstable_by_key(|id| (!set_up(id), *id));
        self.fresh.dedup();
        let since = self.fresh.partition_point(set_up);
        let later = &mut self.fresh[since..];
        for last in (1..later.len()).rev() {
            let pick = self.order.below(last as u32 + 1) as usize;
            later.swap(last, pick);
        }
        for entity in self.fresh.drain(..) {
            let fresh = self.next;
            self.next = fresh
                .checked_add(1)
                .expect("a match tells a side of fewer than 2^32 entities");
            self.given.insert(
                entity,
                Given {
                    name: fresh,
                    named: tick,
                    told: tick,
                },
            );
            self.behind.insert(fresh, entity);
        }
        visit(&mut |id: &mut EntityId| {
            let given = self
                .given
                .get_mut(id)
                .expect("every handle was named above");
            given.told = tick;
            *id = name(given.name);
        });
    }

    fn forget_handle(&mut self, entity: &EntityId) {
        if let Some(given) = self.given.remove(entity) {
            self.behind.remove(&given.name);
        }
    }

    /// Lets go of the names of the other side's heroes, and of their illusions,
    /// once the viewer is actually shown an illusion or Mischief body of the disguise,
    /// and forgets the hero's alias when an exposed disguise ends out of sight.
    /// Hidden illusions never rotate a continuously visible hero's handle.
    fn unmask(&mut self, world: &World, disguised: &[Disguise]) {
        let masked = core::mem::take(&mut self.masked);
        self.visible_disguise_illusions.clear();
        let team = self.team;
        let shows_wire = |id: EntityId| world.of_wire(id).is_some_and(|e| world.shows(team, e));
        for prev in &masked {
            if disguised.iter().all(|disguise| disguise.hero != prev.hero)
                && (prev.mischief_exposed || (prev.illusion_exposed && !shows_wire(prev.hero)))
            {
                self.forget_handle(&prev.hero);
            }
        }
        for disguise in disguised.iter().filter(|disguise| disguise.team != team) {
            let prev = masked.iter().find(|m| m.hero == disguise.hero).copied();
            let sees_hero = shows_wire(disguise.hero);
            let visible_illusions: Vec<EntityId> = disguise
                .illusions
                .iter()
                .copied()
                .filter(|&id| shows_wire(id))
                .collect();
            let sees_illusion = !visible_illusions.is_empty();
            if sees_illusion {
                self.visible_disguise_illusions
                    .push((disguise.hero, visible_illusions));
            }
            let prev_illusion = prev.is_some_and(|m| m.illusion_exposed);
            let prev_mischief = prev.is_some_and(|m| m.mischief_exposed);
            let illusion_exposed =
                !disguise.illusions.is_empty() && (prev_illusion || sees_illusion);
            let mischief_exposed = disguise.mischief && (prev_mischief || sees_hero);
            self.masked.push(MaskedHero {
                hero: disguise.hero,
                illusion_exposed,
                mischief_exposed,
            });
            if (disguise.mischief && sees_hero && !prev_mischief)
                || (!disguise.mischief && prev_mischief)
                || (prev_illusion && disguise.illusions.is_empty() && !sees_hero)
            {
                self.forget_handle(&disguise.hero);
            }
            if sees_illusion {
                for entity in core::iter::once(&disguise.hero).chain(&disguise.illusions) {
                    if self
                        .given
                        .get(entity)
                        .is_some_and(|given| given.named < disguise.newest)
                    {
                        self.forget_handle(entity);
                    }
                }
            }
        }
    }

    /// The simulation handle behind a name, or [`NOBODY`].
    fn behind(&self, id: EntityId) -> EntityId {
        if id.generation != NAME_GENERATION {
            return NOBODY;
        }
        self.behind.get(&id.idx).copied().unwrap_or(NOBODY)
    }

    /// Lets go of the names of entities that are gone and that the side was
    /// not told of for [`KEPT_TICKS`].
    fn sweep(&mut self, world: &World, tick: u32) {
        let behind = &mut self.behind;
        self.given.retain(|entity, given| {
            let keep =
                world.of_wire(*entity).is_some() || tick.saturating_sub(given.told) < KEPT_TICKS;
            if !keep {
                behind.remove(&given.name);
            }
            keep
        });
    }
}

/// A name on the wire.
const fn name(name: u32) -> EntityId {
    EntityId {
        idx: name,
        generation: NAME_GENERATION,
    }
}

/// Every hero with illusions of it standing in `world`, or disguised by
/// Mischief, and their illusions, in slot order, into `disguised`.
fn disguises_into(world: &World, disguised: &mut Vec<Disguise>) {
    disguised.clear();
    for (entity, illusion) in world.illusion.iter() {
        if !world.entities.contains(entity) || world.shows_as(entity) == entity {
            continue;
        }
        let Some(&team) = world.team.get(illusion.of) else {
            continue;
        };
        if world.team.get(entity) != Some(&team) {
            continue;
        }
        let hero = crate::game::wire_id(illusion.of);
        match disguised.iter_mut().find(|disguise| disguise.hero == hero) {
            Some(disguise) => {
                disguise.illusions.push(crate::game::wire_id(entity));
                disguise.newest = disguise.newest.max(illusion.made);
            }
            None => disguised.push(Disguise {
                team,
                hero,
                illusions: vec![crate::game::wire_id(entity)],
                newest: illusion.made,
                mischief: false,
            }),
        }
    }
    for (entity, _) in world.hero.iter() {
        if !world.entities.contains(entity) {
            continue;
        }
        let Some(&team) = world.team.get(entity) else {
            continue;
        };
        let enemy = match team {
            Team::Radiant => Team::Dire,
            Team::Dire => Team::Radiant,
            Team::Neutral | Team::Demo => continue,
        };
        if !world.mischief_disguises(Some(enemy), entity) {
            continue;
        }
        let hero = crate::game::wire_id(entity);
        match disguised.iter_mut().find(|disguise| disguise.hero == hero) {
            Some(disguise) => disguise.mischief = true,
            None => disguised.push(Disguise {
                team,
                hero,
                illusions: Vec::new(),
                newest: 0,
                mischief: true,
            }),
        }
    }
}

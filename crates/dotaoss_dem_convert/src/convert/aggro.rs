//! Whom each unit fights. A replay tells it of towers only. Of others it is worked out as the
//! live server would: from attack orders, from strikes, and from whom a unit faces as it winds up.

use dotaoss_core::{degrees_to_brads, facing_gap, facing_towards, kind_def, rules};
use dotaoss_proto::{
    ActionPhase, AggroView, AttackTarget, Beat, EntityId, EventKind, Order, QueueMode,
    RecordedOrder, SlotOrder, StatusFlags, SwingView, Team, Tick, TickRate, Ticks, UnitKind,
    UnitView, Vec2, WorldView,
};
use rustc_hash::FxHashMap;

/// How long a unit is taken to fight whom it last did, with nothing seen of it since.
const STALE_TICKS: u32 = 90;
/// How far off the way a unit faces the one it swings at may be. It turns straight at that one,
/// but may swing before it has quite turned.
const FACED_GAP: u16 = degrees_to_brads(20);
/// How much nearer to the way it faces another must be for a unit to have turned to that one.
const TURNED_GAP: u16 = degrees_to_brads(3);

/// How near its camp a neutral is home.
const HOME_GAP: i32 = 50;
/// How long a neutral that fights walks towards its camp before it is taken to go home: a chase may
/// turn that way for less.
const HOMEWARD_TICKS: u32 = 4;

/// Whom a unit fights, and since when it has been seen to.
#[derive(Clone, Copy)]
struct Fight {
    target: EntityId,
    seen: u32,
    /// Whether it was ordered to, and to nothing else since.
    ordered: bool,
    /// When it last struck this target.
    struck: Option<u32>,
}

/// A lane creep that an attack order drew onto whoever gave it.
#[derive(Clone, Copy)]
struct Drawn {
    onto: EntityId,
    until: u32,
}

/// A neutral of the jungle's place in its camp, where it was first seen, and since when it has been
/// walking there.
#[derive(Clone, Copy)]
struct Home {
    at: Vec2,
    homeward: Option<u32>,
}

/// Reconstructs `WorldView::aggro`.
#[derive(Default)]
pub(super) struct AggroTracker {
    fights: FxHashMap<EntityId, Fight>,
    drawn: FxHashMap<EntityId, Drawn>,
    /// When an attack order may next draw lane creeps onto a hero, or a tower onto one.
    draws_from: FxHashMap<EntityId, u32>,
    /// Where each hero and each neutral of the jungle stood in the view before.
    stood: FxHashMap<EntityId, Vec2>,
    homes: FxHashMap<EntityId, Home>,
}

impl AggroTracker {
    pub(super) fn observe_orders(&mut self, tick: u32, view: &WorldView, orders: &[SlotOrder]) {
        for slot_order in orders {
            let RecordedOrder::Unit {
                unit,
                ref order,
                queue: QueueMode::Now,
            } = slot_order.order
            else {
                continue;
            };
            let actor = unit.or_else(|| view.player(slot_order.slot).and_then(|p| p.unit));
            let Some(actor) = actor else {
                continue;
            };
            match *order {
                Order::Attack {
                    target: AttackTarget::Unit(target),
                } if target != actor => {
                    let struck = self
                        .fights
                        .get(&actor)
                        .filter(|fight| fight.target == target)
                        .and_then(|fight| fight.struck);
                    self.fights.insert(
                        actor,
                        Fight {
                            target,
                            seen: tick,
                            ordered: true,
                            struck,
                        },
                    );
                    self.draw_bystanders(tick, view, actor, target);
                }
                Order::Move { .. } | Order::MoveDirection { .. } | Order::Attack { .. } => {
                    self.fights.remove(&actor);
                }
                Order::Cast { .. } | Order::Use { .. } | Order::Put { .. } | Order::Take { .. } => {
                    if let Some(fight) = self.fights.get_mut(&actor) {
                        fight.ordered = false;
                    }
                }
                _ => {}
            }
        }
    }

    /// An attack order of a hero at an enemy hero draws the lane creeps and the towers near it.
    fn draw_bystanders(&mut self, tick: u32, view: &WorldView, by: EntityId, at: EntityId) {
        let (Some(hero), Some(mark)) = (view.unit(by), view.unit(at)) else {
            return;
        };
        if hero.kind != UnitKind::Hero || mark.kind != UnitKind::Hero || hero.team == mark.team {
            return;
        }
        let draws_creeps = self.start_wait(tick, by);
        let near = rules::units(rules::HERO_AGGRO_RANGE);
        for other in &view.units {
            if other.team == hero.team
                || !other.pos.within(hero.pos, near)
                || !seen_by(hero, other.team)
            {
                continue;
            }
            if other.kind == UnitKind::Tower {
                self.start_wait(tick, other.id);
            } else if draws_creeps && kind_def(other.kind).lane_creep {
                self.drawn.insert(
                    other.id,
                    Drawn {
                        onto: by,
                        until: tick.saturating_add(rules::ORDER_AGGRO_HOLD_TICKS),
                    },
                );
            }
        }
    }

    /// Whether the wait of `unit` is over, which then starts again.
    fn start_wait(&mut self, tick: u32, unit: EntityId) -> bool {
        let from = self.draws_from.entry(unit).or_insert(tick);
        let over = *from <= tick;
        if over {
            *from = tick.saturating_add(rules::ORDER_AGGRO_COOLDOWN_TICKS);
        }
        over
    }

    /// Takes in the strikes `events` and the skipped ticks of `view` tell.
    pub(super) fn observe_strikes(&mut self, tick: u32, view: &WorldView, events: &[EventKind]) {
        let skipped = view.skipped_ticks.iter().flat_map(|step| &step.events);
        // A volley goes at several at once, but its archer faces the one it fights.
        let mut faced: FxHashMap<EntityId, (u16, EntityId)> = FxHashMap::default();
        for event in skipped.chain(events) {
            if let EventKind::AttackLaunched {
                attacker,
                target: Some(target),
            } = *event
                && target != attacker
            {
                let gap = view
                    .unit(attacker)
                    .zip(view.unit(target))
                    .map_or(u16::MAX, |(attacker, target)| gap_to(attacker, target));
                let nearest = faced.entry(attacker).or_insert((gap, target));
                *nearest = (*nearest).min((gap, target));
            }
        }
        #[expect(
            clippy::iter_over_hash_type,
            reason = "existing FxHashMap iteration; tracked for BTreeMap replacement"
        )]
        for (attacker, (_, target)) in faced {
            let before = self.fights.get(&attacker);
            let ordered = before.is_some_and(|fight| fight.ordered && fight.target == target);
            self.fights.insert(
                attacker,
                Fight {
                    target,
                    seen: tick,
                    ordered,
                    struck: Some(tick),
                },
            );
        }
    }

    pub(super) fn target_of(&self, unit: EntityId) -> Option<EntityId> {
        self.fights.get(&unit).map(|fight| fight.target)
    }

    /// Builds a sorted, validated `Vec<AggroView>` for `view`.
    pub(super) fn project(
        &mut self,
        tick: u32,
        view: &WorldView,
        tower_targets: &FxHashMap<EntityId, EntityId>,
    ) -> Vec<AggroView> {
        self.forget(tick, view);
        for unit in &view.units {
            if of_the_jungle(unit) {
                self.see_homeward(tick, view, unit);
            }
            if self.goes_home(tick, unit.id) {
                self.fights.remove(&unit.id);
            } else if unit.kind == UnitKind::Tower {
                self.fights.remove(&unit.id);
                if let Some(&target) = tower_targets.get(&unit.id)
                    && target != unit.id
                    && attackable(view, target)
                {
                    self.fights.insert(
                        unit.id,
                        Fight {
                            target,
                            seen: tick,
                            ordered: false,
                            struck: None,
                        },
                    );
                }
            } else if winds_up(unit) {
                self.see_windup(tick, view, unit);
            }
        }
        let provoking: Vec<&UnitView> =
            view.units.iter().filter(|unit| may_provoke(unit)).collect();
        let told = view
            .units
            .iter()
            .filter_map(|unit| self.told(tick, view, unit, &provoking))
            .collect();
        self.stood.clear();
        for unit in &view.units {
            if unit.kind == UnitKind::Hero || of_the_jungle(unit) {
                self.stood.insert(unit.id, unit.pos);
            }
        }
        told
    }

    /// Whether a neutral walks back to its camp. It walks for nothing else but to go after whom it
    /// fights.
    fn goes_home(&self, tick: u32, unit: EntityId) -> bool {
        let since = self.homes.get(&unit).and_then(|home| home.homeward);
        since.is_some_and(|since| {
            !self.fights.contains_key(&unit) || tick.saturating_sub(since) >= HOMEWARD_TICKS
        })
    }

    fn see_homeward(&mut self, tick: u32, view: &WorldView, unit: &UnitView) {
        let first_seen = Home {
            at: unit.pos,
            homeward: None,
        };
        let home = *self.homes.entry(unit.id).or_insert(first_seen);
        let ahead = |at| facing_gap(unit.facing, facing_towards(unit.pos, at)) <= FACED_GAP;
        let fight = self.fights.get(&unit.id);
        let chases = fight
            .and_then(|fight| view.unit(fight.target))
            .is_some_and(|prey| ahead(prey.pos));
        let homeward = self.walks(unit)
            && ahead(home.at)
            && !unit.pos.within(home.at, rules::units(HOME_GAP))
            && !chases;
        let homeward = homeward.then(|| home.homeward.unwrap_or(tick));
        self.homes.insert(unit.id, Home { homeward, ..home });
    }

    /// Drops what no longer holds: the dead, the gone, and the fights long out of sight.
    fn forget(&mut self, tick: u32, view: &WorldView) {
        self.fights.retain(|&id, fight| {
            view.unit(id).is_some_and(|unit| {
                let follows = fight.ordered
                    && view
                        .unit(fight.target)
                        .is_none_or(|target| seen_by(target, unit.team));
                unit.hp > 0
                    && attackable(view, fight.target)
                    && (attacks(unit) || follows || tick.saturating_sub(fight.seen) <= STALE_TICKS)
            })
        });
        self.drawn.retain(|_, drawn| tick < drawn.until);
        self.draws_from.retain(|_, from| tick < *from);
        self.homes.retain(|&id, _| view.unit(id).is_some());
    }

    /// A unit that winds up swings at whom it faces: whom it fights already, unless another is
    /// clearly nearer to the way it faces.
    fn see_windup(&mut self, tick: u32, view: &WorldView, unit: &UnitView) {
        let fought = self.fights.get_mut(&unit.id);
        // A thing on the ground, which is no unit, is attacked by order alone.
        let gap = fought.as_ref().map_or(u16::MAX, |fight| {
            view.unit(fight.target)
                .map_or(0, |target| gap_to(unit, target))
        });
        let faced = (gap > TURNED_GAP)
            .then(|| nearest_faced(view, unit))
            .flatten()
            .filter(|&(nearest, _)| nearest < gap.saturating_sub(TURNED_GAP));
        if let Some((_, target)) = faced {
            self.fights.insert(
                unit.id,
                Fight {
                    target,
                    seen: tick,
                    ordered: false,
                    struck: None,
                },
            );
        } else if let Some(fight) = fought {
            fight.seen = tick;
        }
    }

    /// What there is to tell of `unit`, if anything, among the units that [`may_provoke`].
    fn told(
        &self,
        tick: u32,
        view: &WorldView,
        unit: &UnitView,
        provoking: &[&UnitView],
    ) -> Option<AggroView> {
        let fight = self.fights.get(&unit.id);
        let hero = unit.kind == UnitKind::Hero;
        let prey = fight.and_then(|fight| view.unit(fight.target));
        let aggressive = hero && provoking.iter().any(|other| provokes(unit, other));
        let chasing = hero
            && prey.is_some_and(|prey| hostile(unit, prey) && weak_hero(prey))
            && self.walks(unit);
        let draw_wait = self
            .draws_from
            .get(&unit.id)
            .map_or(Ticks::ZERO, |from| Ticks::new(from.saturating_sub(tick)));
        let returning = self.goes_home(tick, unit.id);
        if fight.is_none() && !aggressive && !chasing && !returning && draw_wait == Ticks::ZERO {
            return None;
        }
        let held_for = fight.map(|fight| {
            self.drawn
                .get(&unit.id)
                .filter(|drawn| drawn.onto == fight.target)
                .map_or(Ticks::ZERO, |drawn| {
                    Ticks::new(drawn.until.saturating_sub(tick))
                })
        });
        Some(AggroView {
            unit: unit.id,
            target: fight.map(|fight| fight.target),
            swing: fight
                .filter(|_| winds_up(unit))
                .and_then(|fight| swing_at(Tick::new(tick), unit, fight.target)),
            returning,
            held_for,
            draw_wait: Some(draw_wait),
            engaged: fight.is_some_and(|fight| {
                unit.kind == UnitKind::Tower
                    || attacks(unit)
                    || fight.struck.is_some_and(|struck| {
                        tick.saturating_sub(struck)
                            <= TickRate::DOTA.ticks_ceil(unit.attack_time).count()
                            && prey.is_none_or(|prey| in_reach(unit, prey))
                    })
            }),
            aggressive,
            chasing,
        })
    }

    /// Whether a unit goes on foot: it attacks nobody, is not thrown, and stands where it did not.
    fn walks(&self, unit: &UnitView) -> bool {
        unit.action.is_none()
            && unit.forced.is_none()
            && self.stood.get(&unit.id).is_some_and(|&at| at != unit.pos)
    }
}

fn of_the_jungle(unit: &UnitView) -> bool {
    unit.kind == UnitKind::CreepNeutral && unit.team == Team::Neutral && unit.hp > 0
}

fn winds_up(unit: &UnitView) -> bool {
    unit.action
        .is_some_and(|action| action.phase == ActionPhase::AttackWindup)
}

fn attacks(unit: &UnitView) -> bool {
    winds_up(unit)
        || unit
            .action
            .is_some_and(|action| action.phase == ActionPhase::AttackBackswing)
}

/// How far `other` is off the way `unit` faces.
fn gap_to(unit: &UnitView, other: &UnitView) -> u16 {
    facing_gap(unit.facing, facing_towards(unit.pos, other.pos))
}

/// The unit in reach of `unit` that is nearest to the way it faces, and how far off that way it is.
fn nearest_faced(view: &WorldView, unit: &UnitView) -> Option<(u16, EntityId)> {
    view.units
        .iter()
        .filter(|other| {
            other.kind != UnitKind::Ward && hostile(unit, other) && in_reach(unit, other)
        })
        .map(|other| (gap_to(unit, other), other.id))
        .min()
        .filter(|&(gap, _)| gap <= FACED_GAP)
}

/// Whether `team` sees `unit`. The jungle's own sight is not told.
fn seen_by(unit: &UnitView, team: Team) -> bool {
    team == Team::Neutral || unit.seen_by.is_none_or(|seen| seen.by(team))
}

fn hostile(unit: &UnitView, other: &UnitView) -> bool {
    other.team != unit.team && other.hp > 0 && seen_by(other, unit.team)
}

fn in_reach(unit: &UnitView, other: &UnitView) -> bool {
    let hulls = unit.collision + other.collision;
    let reach = unit.attack_range + rules::units(rules::ATTACK_RANGE_LEEWAY) + hulls;
    unit.pos.within(other.pos, reach)
}

/// Whether a hero may carry itself aggressively for `other`.
fn may_provoke(other: &UnitView) -> bool {
    const SPARED: u32 = StatusFlags::INVULNERABLE | StatusFlags::UNTARGETABLE;
    other.hp > 0
        && other.team != Team::Neutral
        && !kind_def(other.kind).structure
        && other.statuses.bits & SPARED == 0
}

/// Whether a hero does so for one that [`may_provoke`] it, as the live server has it.
fn provokes(hero: &UnitView, other: &UnitView) -> bool {
    let margin = rules::units(rules::AGGRESSIVE_STANCE_MARGIN);
    hostile(hero, other)
        && hero
            .pos
            .within(other.pos, hero.attack_range + margin + other.bound)
}

/// Whether a hero is down to a quarter of its health.
fn weak_hero(unit: &UnitView) -> bool {
    unit.kind == UnitKind::Hero && i64::from(unit.hp) * 4 <= i64::from(unit.max_hp)
}

/// Whether the view carries `target`, alive or a thing on the ground.
fn attackable(view: &WorldView, target: EntityId) -> bool {
    view.unit(target).is_some_and(|unit| unit.hp > 0)
        || view.loot.binary_search_by_key(&target, |l| l.id).is_ok()
}

/// The swing of a unit in its windup at `target`.
fn swing_at(now: Tick, unit: &UnitView, target: EntityId) -> Option<SwingView> {
    let elapsed_beats = unit.action?.phase_zero.until(now);
    let elapsed = (elapsed_beats / Beat::PER_TICK) as u32;
    let point = TickRate::DOTA.ticks(unit.attack_point).count();
    Some(SwingView {
        target,
        strike_in: Ticks::new(point.saturating_sub(elapsed).max(1)),
    })
}

#[cfg(test)]
mod tests {
    use super::super::combat_state::tests::minimal_unit;
    use super::*;
    use dotaoss_proto::{Fixed, NavTarget, SeenBy, SkippedTick, SlotId, UnitActionView};

    const HERO: EntityId = EntityId::new(1, 0);
    const AHEAD: EntityId = EntityId::new(2, 0);
    const ASIDE: EntityId = EntityId::new(3, 0);

    fn at(unit: EntityId, team: Team, x: i32, y: i32) -> UnitView {
        UnitView {
            team,
            pos: Vec2::from_ints(x, y),
            ..minimal_unit(unit)
        }
    }

    fn hero(unit: EntityId, team: Team, x: i32, y: i32) -> UnitView {
        UnitView {
            kind: UnitKind::Hero,
            ..at(unit, team, x, y)
        }
    }

    fn winding_up(unit: UnitView) -> UnitView {
        UnitView {
            action: Some(UnitActionView {
                began: Tick::new(100),
                phase: ActionPhase::AttackWindup,
                phase_zero: Beat::at(Tick::new(100)),
                inflictor: None,
            }),
            ..unit
        }
    }

    /// A hero that faces an enemy, while another stands nearer to its side.
    fn standoff() -> WorldView {
        WorldView {
            units: vec![
                hero(HERO, Team::Radiant, 5000, 5000),
                at(AHEAD, Team::Dire, 5190, 5000),
                at(ASIDE, Team::Dire, 5000, 5100),
            ],
            ..WorldView::default()
        }
    }

    fn told(
        tracker: &mut AggroTracker,
        tick: u32,
        view: &WorldView,
        of: EntityId,
    ) -> Option<AggroView> {
        let told = tracker.project(tick, view, &FxHashMap::default());
        told.into_iter().find(|told| told.unit == of)
    }

    fn order(tracker: &mut AggroTracker, tick: u32, view: &WorldView, order: Order) {
        let slot = SlotId::new(0).unwrap();
        let order = SlotOrder::unit(slot, Some(HERO), order, QueueMode::Now);
        tracker.observe_orders(tick, view, &[order]);
    }

    fn attack(target: EntityId) -> Order {
        Order::Attack {
            target: AttackTarget::Unit(target),
        }
    }

    fn strike(target: EntityId) -> EventKind {
        EventKind::AttackLaunched {
            attacker: HERO,
            target: Some(target),
        }
    }

    #[test]
    fn a_unit_that_winds_up_swings_at_whom_it_faces() {
        let mut view = standoff();
        view.units[0] = winding_up(view.units[0].clone());
        let told = told(&mut AggroTracker::default(), 100, &view, HERO).unwrap();
        assert_eq!(told.target, Some(AHEAD));
        assert_eq!(told.swing.map(|swing| swing.target), Some(AHEAD));
        assert!(told.engaged);
    }

    #[test]
    fn a_swing_is_counted_down_in_ticks_at_the_speed_of_the_attack() {
        // 0.3 seconds from the start of the attack to the blow, 9 ticks, at any speed.
        let left = |attack_speed: i32, elapsed_clock_beats: u64| {
            let mut unit = winding_up(minimal_unit(HERO));
            unit.attack_speed = Fixed::from_int(attack_speed);
            let now = Tick::new(100);
            unit.action = Some(UnitActionView {
                began: now,
                phase: ActionPhase::AttackWindup,
                phase_zero: Beat::new(Beat::at(now).get().saturating_sub(elapsed_clock_beats)),
                inflictor: None,
            });
            swing_at(now, &unit, AHEAD).unwrap().strike_in.count()
        };
        assert_eq!(left(100, 0), 9);
        assert_eq!(left(100, 4_000), 5);
        assert_eq!(left(200, 4_000), 5);
        assert_eq!(left(100, 12_000), 1);
    }

    #[test]
    fn a_unit_that_turned_to_another_swings_at_whom_it_fought_no_more() {
        let mut view = standoff();
        let mut tracker = AggroTracker::default();
        tracker.observe_strikes(100, &view, &[strike(ASIDE)]);
        assert_eq!(
            told(&mut tracker, 100, &view, HERO).unwrap().target,
            Some(ASIDE)
        );
        view.units[0] = winding_up(view.units[0].clone());
        assert_eq!(
            told(&mut tracker, 110, &view, HERO).unwrap().target,
            Some(AHEAD)
        );
    }

    #[test]
    fn a_unit_nobody_stands_before_keeps_whom_it_fought() {
        let mut view = standoff();
        let mut tracker = AggroTracker::default();
        tracker.observe_strikes(100, &view, &[strike(ASIDE)]);
        view.units[0] = winding_up(view.units[0].clone());
        view.units[1].pos = Vec2::from_ints(9000, 5000);
        assert_eq!(
            told(&mut tracker, 110, &view, HERO).unwrap().target,
            Some(ASIDE)
        );
    }

    #[test]
    fn a_unit_does_not_swing_at_whom_its_side_does_not_see() {
        let mut view = standoff();
        view.units[0] = winding_up(view.units[0].clone());
        view.units[1].seen_by = Some(SeenBy {
            radiant: false,
            dire: true,
        });
        let told = told(&mut AggroTracker::default(), 100, &view, HERO).unwrap();
        assert_eq!(told.target, None);
    }

    #[test]
    fn a_volley_is_loosed_at_the_one_its_archer_faces() {
        let mut view = standoff();
        view.skipped_ticks = vec![SkippedTick {
            tick: Tick::new(99),
            events: vec![strike(ASIDE), strike(AHEAD)],
        }];
        let mut tracker = AggroTracker::default();
        tracker.observe_strikes(100, &view, &[]);
        assert_eq!(
            told(&mut tracker, 100, &view, HERO).unwrap().target,
            Some(AHEAD)
        );
    }

    #[test]
    fn a_neutral_that_walks_to_its_camp_and_not_at_its_prey_returns() {
        let mut view = standoff();
        view.units[0].team = Team::Radiant;
        let neutral = &mut view.units[1];
        neutral.kind = UnitKind::CreepNeutral;
        neutral.team = Team::Neutral;
        neutral.pos = Vec2::from_ints(6000, 5000);
        let mut tracker = AggroTracker::default();
        let mut step = |tick, x, faces: i32| {
            let neutral = &mut view.units[1];
            neutral.pos = Vec2::from_ints(x, 5000);
            neutral.facing = facing_towards(neutral.pos, Vec2::from_ints(faces, 5000));
            let blow = EventKind::AttackLaunched {
                attacker: AHEAD,
                target: Some(HERO),
            };
            if tick == 2 {
                tracker.observe_strikes(tick, &view, &[blow]);
            }
            told(&mut tracker, tick, &view, AHEAD).map(|told| (told.target, told.returning))
        };
        assert_eq!(step(0, 6000, 5000), None);
        assert_eq!(step(2, 5900, 5000), Some((Some(HERO), false)), "after it");
        assert_eq!(step(4, 5800, 5000), Some((Some(HERO), false)));
        let turned = Some((Some(HERO), false));
        assert_eq!(step(6, 5820, 6000), turned, "it may only turn about");
        assert_eq!(step(8, 5840, 6000), turned);
        assert_eq!(step(10, 5860, 6000), Some((None, true)), "back again");
        assert_eq!(step(12, 5990, 6000), None, "home");
        assert_eq!(step(14, 5990, 6000), None);
    }

    #[test]
    fn an_attack_order_holds_until_another_order() {
        let view = standoff();
        let mut tracker = AggroTracker::default();
        order(&mut tracker, 100, &view, attack(ASIDE));
        let walking_up = told(&mut tracker, 1_000, &view, HERO).unwrap();
        assert_eq!(
            (walking_up.target, walking_up.engaged),
            (Some(ASIDE), false)
        );
        let target = NavTarget::Pos(Vec2::from_ints(4000, 4000));
        order(&mut tracker, 1_001, &view, Order::Move { target });
        assert_eq!(told(&mut tracker, 1_001, &view, HERO).unwrap().target, None);
    }

    #[test]
    fn a_unit_is_engaged_between_two_strikes_while_its_prey_is_in_reach() {
        let mut view = standoff();
        let mut tracker = AggroTracker::default();
        tracker.observe_strikes(100, &view, &[strike(AHEAD)]);
        // An attack takes 1.7 seconds.
        assert!(told(&mut tracker, 151, &view, HERO).unwrap().engaged);
        assert!(!told(&mut tracker, 152, &view, HERO).unwrap().engaged);
        view.units[1].pos = Vec2::from_ints(6000, 5000);
        assert!(!told(&mut tracker, 110, &view, HERO).unwrap().engaged);
    }

    #[test]
    fn a_hero_is_aggressive_for_an_enemy_in_reach_and_not_for_its_order() {
        let mut view = standoff();
        let aggressive = |view: &WorldView| {
            let mut tracker = AggroTracker::default();
            order(&mut tracker, 100, view, attack(AHEAD));
            told(&mut tracker, 100, view, HERO).unwrap().aggressive
        };
        view.units.truncate(2);
        // The range of its attack, 250 more and the hull of the enemy.
        view.units[1].pos = Vec2::from_ints(5000 + 150 + 250 + 24, 5000);
        assert!(aggressive(&view));
        view.units[1].team = Team::Neutral;
        assert!(!aggressive(&view));
        view.units[1].team = Team::Dire;
        view.units[1].kind = UnitKind::Tower;
        assert!(!aggressive(&view));
        view.units[1].kind = UnitKind::CreepMelee;
        view.units[1].pos = Vec2::from_ints(5000 + 150 + 250 + 25, 5000);
        assert!(!aggressive(&view));
    }

    #[test]
    fn a_hero_chases_a_hero_down_to_a_quarter_of_its_health_while_it_walks() {
        let chasing = |hp: i32, step: i32| {
            let mut view = standoff();
            view.units[1] = UnitView {
                hp,
                max_hp: 1_000,
                ..hero(AHEAD, Team::Dire, 7000, 5000)
            };
            let mut tracker = AggroTracker::default();
            order(&mut tracker, 100, &view, attack(AHEAD));
            told(&mut tracker, 100, &view, HERO);
            view.units[0].pos.x += Fixed::from_int(step);
            told(&mut tracker, 102, &view, HERO).unwrap().chasing
        };
        assert!(chasing(250, 20));
        assert!(!chasing(251, 20));
        assert!(!chasing(250, 0));
    }

    #[test]
    fn an_order_at_an_enemy_hero_draws_the_creeps_and_the_tower_near_it() {
        let (tower, far) = (EntityId::new(4, 0), EntityId::new(5, 0));
        let mut view = standoff();
        view.units[1] = hero(AHEAD, Team::Dire, 5190, 5000);
        view.units.push(UnitView {
            kind: UnitKind::Tower,
            ..at(tower, Team::Dire, 5500, 5000)
        });
        view.units.push(at(far, Team::Dire, 5000, 5501));
        let mut tracker = AggroTracker::default();
        order(&mut tracker, 100, &view, attack(AHEAD));
        let struck = |attacker| EventKind::AttackLaunched {
            attacker,
            target: Some(HERO),
        };
        tracker.observe_strikes(110, &view, &[struck(ASIDE), struck(far)]);
        // The hero may not draw them again for 3 seconds, nor may the tower be drawn.
        order(&mut tracker, 120, &view, attack(AHEAD));
        let wait = |told: Option<AggroView>| told.unwrap().draw_wait.unwrap().count();
        let held = |told: Option<AggroView>| told.unwrap().held_for.unwrap().count();
        assert_eq!(wait(told(&mut tracker, 130, &view, HERO)), 60);
        assert_eq!(wait(told(&mut tracker, 130, &view, tower)), 60);
        // A creep drawn holds to the hero for 2.3 seconds. One out of reach was not.
        assert_eq!(held(told(&mut tracker, 130, &view, ASIDE)), 39);
        assert_eq!(held(told(&mut tracker, 130, &view, far)), 0);
        assert_eq!(wait(told(&mut tracker, 130, &view, far)), 0);
    }
}

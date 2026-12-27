//! Which of a hero's bodies a combat log line speaks of when it names the hero as the one that
//! struck or cast: Meepo and his clones, Arc Warden and his double all bear one name.

use dotaoss_proto::{EntityId, EventKind, Inflictor, UnitKind, UnitView, WorldView};
use rustc_hash::FxHashSet;

/// The units that bear the name of `named` and may each have done what it is told to, when there
/// are several: the bodies of a hero, illusions aside, or creeps of one kind.
fn namesakes(view: &WorldView, named: EntityId) -> impl Iterator<Item = &UnitView> {
    let named = view.unit(named);
    let alike = view
        .units
        .iter()
        .filter(move |unit| named.is_some_and(|named| shares_its_name(named, unit)));
    let several = alike.clone().nth(1).is_some();
    alike.filter(move |_| several)
}

/// The bodies that bear the name of the hero `named`, illusions aside, when there are several.
pub(crate) fn bodies_of(view: &WorldView, named: EntityId) -> impl Iterator<Item = &UnitView> {
    let of_a_hero = view
        .unit(named)
        .is_some_and(|unit| unit.kind == UnitKind::Hero);
    namesakes(view, named).filter(move |_| of_a_hero)
}

fn shares_its_name(named: &UnitView, other: &UnitView) -> bool {
    other.kind == named.kind
        && other.team == named.team
        && if named.kind == UnitKind::Hero {
            other.hero == named.hero && !other.is_illusion
        } else {
            // A unit with no template has no name to share but that of its kind.
            other.template == named.template
        }
}

/// Gives each melee blow told as a hero's to the body that struck at its tick: of `strikers`,
/// each once, the one nearest to whom the blow hit.
pub(super) fn name_who_struck(
    view: &WorldView,
    strikers: &FxHashSet<EntityId>,
    events: &mut [EventKind],
) {
    let mut spent: FxHashSet<EntityId> = FxHashSet::default();
    for event in events {
        let EventKind::Damaged {
            source: Some(source),
            target,
            inflictor: None,
            ..
        } = event
        else {
            continue;
        };
        let struck_at = view.unit(*target).map(|unit| unit.pos);
        let striker = bodies_of(view, *source)
            .filter(|body| strikers.contains(&body.id) && !spent.contains(&body.id))
            .min_by_key(|body| {
                let gap = struck_at.map_or(0, |at| super::dist_sq_vec2(body.pos, at));
                (gap, body.id)
            });
        if let Some(striker) = striker {
            spent.insert(striker.id);
            *source = striker.id;
        }
    }
}

/// Gives each cast to the one of its caster's name whose ability or item has just begun to cool
/// down: the one with the most of it left.
pub(super) fn name_who_cast(view: &WorldView, events: &mut [EventKind]) {
    let mut spent: FxHashSet<(EntityId, Inflictor)> = FxHashSet::default();
    for event in events {
        let (caster, with) = match event {
            EventKind::AbilityCast {
                caster, ability, ..
            } => (caster, Inflictor::Ability(*ability)),
            EventKind::ItemUsed {
                caster: Some(caster),
                item,
                ..
            } => (caster, Inflictor::Item(*item)),
            _ => continue,
        };
        let cast = namesakes(view, *caster)
            .filter(|body| !spent.contains(&(body.id, with)))
            .filter_map(|body| Some((cooling(body, with)?, body.id)))
            .max_by_key(|&(left, id)| (left, std::cmp::Reverse(id)));
        if let Some((_, body)) = cast {
            spent.insert((body, with));
            *caster = body;
        }
    }
}

fn cooling(body: &UnitView, with: Inflictor) -> Option<u32> {
    let left = match with {
        Inflictor::Ability(ability) => body
            .abilities
            .iter()
            .chain(body.hidden_abilities())
            .find(|held| held.id == ability)?
            .cooldown_left()
            .count(),
        Inflictor::Item(item) => body
            .items
            .iter()
            .flatten()
            .chain(&body.town_portal)
            .find(|held| held.id == item)?
            .cooldown_left()
            .count(),
        Inflictor::MapRule(_) => return None,
    };
    (left > 0).then_some(left)
}

#[cfg(test)]
mod tests {
    use super::super::combat_state::tests::minimal_unit;
    use super::*;
    use dotaoss_proto::{AbilityId, AbilityView, Aim, DamageKind, HeroId, Ticks, Vec2};

    fn body(index: u32, x: i32) -> UnitView {
        let mut unit = minimal_unit(EntityId::new(index, 1));
        unit.kind = UnitKind::Hero;
        unit.hero = Some(HeroId::MEEPO);
        unit.pos = Vec2::from_ints(x, 0);
        unit
    }

    fn meepos() -> (WorldView, [EntityId; 3]) {
        let bodies = [body(10, 0), body(11, 100), body(12, 200)];
        let ids = [0, 1, 2].map(|at: usize| bodies[at].id);
        let mut creep = minimal_unit(EntityId::new(20, 1));
        creep.pos = Vec2::from_ints(250, 0);
        let view = WorldView {
            units: bodies.into_iter().chain([creep]).collect(),
            ..WorldView::default()
        };
        (view, ids)
    }

    fn blow(source: EntityId) -> EventKind {
        EventKind::Damaged {
            source: Some(source),
            target: EntityId::new(20, 1),
            amount: 40,
            kind: DamageKind::Physical,
            inflictor: None,
            removal: false,
            critical: false,
        }
    }

    #[test]
    fn a_blow_is_the_body_s_that_struck_and_two_blows_are_two_bodies() {
        let (view, [hero, near, nearest]) = meepos();
        let mut events = [blow(hero), blow(hero), blow(hero)];
        name_who_struck(&view, &FxHashSet::from_iter([near, nearest]), &mut events);
        assert_eq!(events, [blow(nearest), blow(near), blow(hero)]);
    }

    #[test]
    fn a_cast_is_the_body_s_whose_cooldown_has_just_begun() {
        for kind in [UnitKind::Hero, UnitKind::CreepNeutral] {
            assert_the_cast_goes_to_whom_cools(kind);
        }
    }

    fn assert_the_cast_goes_to_whom_cools(kind: UnitKind) {
        let (mut view, [hero, clone, _]) = meepos();
        for unit in &mut view.units {
            unit.kind = kind;
        }
        for (at, left) in [(0, 30), (1, 178)] {
            view.units[at].abilities.push(AbilityView {
                id: AbilityId::POOF,
                level: Some(1),
                max_level: 4,
                aim: Aim::Own,
                passive: false,
                on: false,
                own: Some(dotaoss_proto::OwnAbilityView {
                    cooldown: Some(dotaoss_proto::CooldownView {
                        left: Ticks::new(left),
                        total: Ticks::new(left),
                    }),
                    enabled: true,
                    ..Default::default()
                }),
            });
        }
        let cast = |caster| EventKind::AbilityCast {
            caster,
            ability: AbilityId::POOF,
            point: None,
            aim_end: None,
            target: None,
            facing: None,
            level: None,
            audience: None,
        };
        let mut events = [cast(hero)];
        name_who_cast(&view, &mut events);
        assert_eq!(events, [cast(clone)]);
    }

    #[test]
    fn a_cast_of_a_unit_with_no_template_is_not_taken_from_it_by_one_of_another_kind() {
        let cooling = |at: usize, kind: UnitKind| {
            let mut unit = body(at as u32, 0);
            unit.kind = kind;
            unit.hero = None;
            unit.template = None;
            let mut ab = crate::kit::tests::stub_ability(AbilityId::POOF);
            ab.set_cooldown_left(Ticks::new(90));
            unit.abilities.push(ab);
            unit
        };
        let mut caster = cooling(10, UnitKind::CreepNeutral);
        caster.abilities[0].set_cooldown_left(Ticks::ZERO);
        let named = caster.id;
        let view = WorldView {
            units: vec![caster, cooling(11, UnitKind::Ward)],
            ..WorldView::default()
        };
        let mut events = [EventKind::AbilityCast {
            caster: named,
            ability: AbilityId::POOF,
            point: None,
            aim_end: None,
            target: None,
            facing: None,
            level: None,
            audience: None,
        }];
        name_who_cast(&view, &mut events);
        assert!(matches!(events, [EventKind::AbilityCast { caster, .. }] if caster == named));
    }
}

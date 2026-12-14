//! The other side cannot tell a hero from its illusions by anything it is
//! told; the hero's own side can.

use dotaoss_core::{ModifierKind, rules};
use dotaoss_proto::{EventKind, Team, Vec2};

use crate::game::{Entity, Illusion, Modifier, UnitOrder, World};

/// How long a stand-in illusion lasts.
const STAND_IN_TICKS: u32 = 20 * dotaoss_core::rules::TICKS_PER_SECOND;

/// A stand-in for what an illusion maker makes: a body of the hero's seat
/// and kind at `at`, with the hero's level, abilities, items, modifiers
/// (its souls among them), health and mana, facing as it does and standing
/// still, an illusion of it for [`STAND_IN_TICKS`], the other side's aims at
/// the hero called off.
pub(super) fn stand_in_illusion(world: &mut World, hero: Entity, at: Vec2) -> Entity {
    let team = *world.team.get(hero).expect("a side");
    let slot = *world.owner.get(hero).expect("a seat");
    let kind = *world.hero.get(hero).expect("a hero");
    let illusion = world.spawn_hero(team, at, slot, kind);
    let level = *world.level.get(hero).expect("a level");
    let book = world.abilities.get(hero).expect("a kit").clone();
    let bag = world.inventory.get(hero).expect("a bag").clone();
    let modifiers = world.modifiers.get(hero).cloned();
    let health = *world.health.get(hero).expect("health");
    let mana = *world.mana.get(hero).expect("mana");
    let facing = world.transform.get(hero).expect("standing").facing;
    world.level.insert(illusion, level);
    world.abilities.insert(illusion, book);
    world.inventory.insert(illusion, bag);
    if let Some(modifiers) = modifiers {
        world.modifiers.insert(illusion, modifiers);
    }
    world.health.insert(illusion, health);
    world.mana.insert(illusion, mana);
    world.transform.get_mut(illusion).expect("standing").facing = facing;
    world.set_order(illusion, UnitOrder::Stand);
    world.illusion.insert(
        illusion,
        Illusion {
            of: hero,
            controller: None,
            made: world.tick,
            dealt_bp: rules::NOMINAL_BP,
            taken_bp: rules::NOMINAL_BP,
            item_potency: dotaoss_core::ItemPotency::ILLUSION,
            strong: false,
            full_vision: false,
        },
    );
    world.put_modifier(
        illusion,
        Modifier::new(
            ModifierKind::Illusion,
            Some(hero),
            None,
            Some(STAND_IN_TICKS),
        ),
    );
    world.call_off_aims_at(hero);
    world.settle();
    illusion
}

#[test]
fn hidden_dealer_non_hero_death_clears_credited_hero() {
    use crate::game::{Event, EventVisibility};
    use dotaoss_proto::EntityId;

    let id = |idx| EntityId { idx, generation: 1 };
    let events = [Event::Fact {
        kind: EventKind::Died {
            unit: id(10),
            killer: Some(id(1)),
            denied: false,
            gold: 0,
            bounty: Some(40),
            assists: 0b10,
            awards: None,
            credited_hero: Some(Box::new(id(2))),
            bounty_gross: None,
        },
        visible_to: EventVisibility::Everyone,
        gold_hidden_from: Some(Team::Dire),
        source_told_to: EventVisibility::of(true, false),
    }];
    let dire = crate::game::perspective::visible_events(&events, Some(Team::Dire));
    let Some(EventKind::Died {
        killer,
        bounty,
        assists,
        credited_hero,
        ..
    }) = dire.first()
    else {
        panic!("expected Died event");
    };
    assert_eq!(
        (*killer, *bounty, *assists, credited_hero.as_deref()),
        (None, None, 0, None)
    );
}

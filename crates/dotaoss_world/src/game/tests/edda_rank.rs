//! Eldwurm's Edda raises one basic ability a rank past the last its script has numbers for. What reads a number by rank must
//! have an answer there: half a step past the last one, as Dota 7.42a (build 7029) gives.

use dotaoss_core::heroes::undying::TOMBSTONE_UNITS;
use dotaoss_core::heroes::winter_wyvern::edda_can_upgrade;
use dotaoss_core::{Damage, HEROES, ModifierKind, QUARTERS_A_PIP, Talent, learn_group, rules};
use dotaoss_proto::{
    AbilityId, AbilitySlot, AttackTarget, Fixed, HeroId, ItemId, Order, QueueMode, SlotId,
    TalentSlot, Target, Team, Vec2,
};

use super::support::{
    HeroTestFixture, burns_on, give_item_slot, grant_scepter, grant_shard, grant_talent,
    spawn_creep, stats_of,
};
use crate::game::{Command, Entity, World, wire_id};

/// The last rank the script has numbers for.
fn last_rank(id: AbilityId) -> u8 {
    dotaoss_core::ability_def(id).map_or(0, |def| def.max_level)
}

/// A hero of level 30 with every ability learned and an Edda in its bag.
fn holds_edda(hero: HeroId) -> HeroTestFixture {
    let mut fx = HeroTestFixture::new(hero, 250);
    let book = fx.world.abilities.get(fx.hero).expect("a book");
    let ranks: Vec<u8> = book.slots.iter().map(|held| last_rank(held.id)).collect();
    fx.set_level_and_skills(fx.hero, 30, ranks);
    give_item_slot(&mut fx.world, fx.hero, ItemId::ELDWURMS_EDDA);
    fx
}

/// The same hero once it drank the Edda for `ability`, by order.
fn drank_edda(hero: HeroId, ability: AbilityId) -> HeroTestFixture {
    let mut fx = holds_edda(hero);
    let slot = fx.projected_slot(ability);
    fx.order(0, Order::ConsumeEdda { slot });
    let rank = fx.world.carried_level(fx.hero, ability);
    assert_eq!(rank, last_rank(ability) + 1);
    fx
}

/// Fills the health of the hero and its foe.
fn refill(fx: &mut HeroTestFixture) {
    for unit in [fx.hero, fx.foe] {
        let most = stats_of(&fx.world, unit).max_hp;
        fx.world.health.get_mut(unit).expect("a hero").hp = most;
    }
}

/// Orders `ability` cast and plays on until its cast point is over.
fn cast(fx: &mut HeroTestFixture, ability: AbilityId, target: Target) {
    let slot = fx.projected_slot(ability);
    fx.order(0, Order::Cast { slot, target });
    fx.step(25);
}

/// What of `kind` `unit` wears, and for how many ticks it was put on.
fn worn(world: &World, unit: Entity, kind: fn(&ModifierKind) -> bool) -> (ModifierKind, u32) {
    let on_it = world.modifiers.get(unit).expect("modifiers");
    let held = on_it.active().find(|held| kind(&held.kind));
    let held = held.expect("it is worn");
    (held.kind, held.ticks_total.expect("a while"))
}

// -------------------------------------------------------------------------------------------------- tables read by rank

#[test]
fn a_feast_at_the_eddas_rank_feeds_on_eleven_and_hastes_half_a_step_more() {
    let mut fx = drank_edda(HeroId::SHADOW_FIEND, AbilityId::FEAST_OF_SOULS);
    // Out of reach of one another's blows, within the feast's.
    for at in 0..14 {
        spawn_creep(
            &mut fx.world,
            Team::Dire,
            fx.mid + Vec2::from_ints(-350 + 50 * at, 400),
        );
    }
    let calm = stats_of(&fx.world, fx.hero);
    let slot = fx.projected_slot(AbilityId::FEAST_OF_SOULS);
    fx.order(
        0,
        Order::Cast {
            slot,
            target: Target::None,
        },
    );
    let hasted = stats_of(&fx.world, fx.hero);
    // 80 and half of the 15 between the ranks before, 10 % and half of 2.
    assert_eq!(hasted.attack_speed - calm.attack_speed, Fixed::from_int(87));
    let pace = calm.move_speed + calm.move_speed.mul_ratio(11, 100);
    assert!((hasted.move_speed - pace).raw.abs() < Fixed::ONE.raw);

    // 10 and half of 2 to feed on, two of them each half second.
    fx.step(6 * rules::FEAST_PERIOD_TICKS + 5);
    let fed = |fx: &HeroTestFixture| fx.world.feast.get(fx.hero).map(|feast| feast.fed.len());
    assert_eq!(fed(&fx), Some(11));
    fx.step(2 * rules::FEAST_PERIOD_TICKS);
    assert_eq!(fed(&fx), Some(11));
}

#[test]
fn a_shadowraze_at_the_eddas_rank_stacks_half_a_step_more_with_its_talent() {
    for raze in [
        AbilityId::RAZE_NEAR,
        AbilityId::RAZE_MID,
        AbilityId::RAZE_FAR,
    ] {
        for (talented, stack) in [(false, 90), (true, 120)] {
            let mut fx = drank_edda(HeroId::SHADOW_FIEND, raze);
            if talented {
                grant_talent(&mut fx.world, fx.hero, Talent::RazeStackDamage);
            }
            fx.world.wtf = true;
            let reach = [
                (AbilityId::RAZE_NEAR, 200),
                (AbilityId::RAZE_MID, 450),
                (AbilityId::RAZE_FAR, 700),
            ];
            let (_, reach) = reach
                .into_iter()
                .find(|(id, _)| *id == raze)
                .expect("a raze");
            let mut burns = Vec::new();
            for _ in 0..3 {
                // They fight in between, so each raze finds them as the first did.
                refill(&mut fx);
                let stands = [(fx.hero, 0), (fx.foe, reach)];
                for (unit, east) in stands {
                    let at = fx.world.transform.get_mut(unit).expect("it stands");
                    at.pos = fx.mid + Vec2::from_ints(east, 0);
                    at.facing = dotaoss_proto::Angle { brads: 0 };
                }
                let slot = fx.projected_slot(raze);
                fx.order(
                    0,
                    Order::Cast {
                        slot,
                        target: Target::None,
                    },
                );
                for _ in 0..25 {
                    let events = fx.world.advance_trusted(&[]);
                    burns.extend(burns_on(&events, fx.foe));
                }
            }
            // 280 and half of the 65 between the ranks before; each raze before adds `stack`.
            let resist = stats_of(&fx.world, fx.foe).magic_resist;
            let lands = |raw| Damage::whole(raw).resisted(resist).ceil();
            let raws = [0, 1, 2].map(|before| 312 + stack * before);
            assert_eq!(burns, raws.map(lands), "{raze:?}");
        }
    }
}

#[test]
fn a_meat_shield_at_the_eddas_rank_blocks_and_lasts_half_a_step_more() {
    let mut fx = drank_edda(HeroId::PUDGE, AbilityId::MEAT_SHIELD);
    cast(&mut fx, AbilityId::MEAT_SHIELD, Target::None);
    let shield = |kind: &ModifierKind| matches!(kind, ModifierKind::MeatShield { .. });
    let (kind, ticks) = worn(&fx.world, fx.hero, shield);
    // 26 and half of 6, 7 seconds and half of one.
    assert_eq!(kind, ModifierKind::MeatShield { amount: 29 });
    assert_eq!(ticks, 15 * rules::TICKS_PER_SECOND / 2);
}

#[test]
fn a_tombstone_at_the_eddas_rank_is_the_last_ranks_unit_with_the_ranks_own_hits() {
    let mut fx = drank_edda(HeroId::UNDYING, AbilityId::TOMBSTONE);
    let at = fx.mid + Vec2::from_ints(0, 300);
    cast(&mut fx, AbilityId::TOMBSTONE, Target::Pos(at));
    let stone = fx.world.entities.iter().find(|&unit| {
        let def = fx.world.def.get(unit);
        def.is_some_and(|def| core::ptr::eq(def.0, &TOMBSTONE_UNITS[3]))
    });
    let stone = stone.expect("the tombstone of rank four");
    // 8 and half of one hits, of which the whole ones count.
    let hits = Fixed::from_int(8 * QUARTERS_A_PIP);
    assert_eq!(stats_of(&fx.world, stone).max_hp, hits);
    let (_, ticks) = worn(&fx.world, stone, |kind| *kind == ModifierKind::TimedLife);
    assert_eq!(ticks, 30 * rules::TICKS_PER_SECOND);
}

// ------------------------------------------------------------------------------------------------ all the Edda can raise

/// Everything a cast may be aimed at: the foe, a creep of each side, the caster, the ground and nothing.
fn targets(fx: &HeroTestFixture, creeps: [Entity; 2]) -> Vec<Target> {
    let at = fx.world.pos(fx.foe).unwrap_or(fx.mid);
    let end = at + Vec2::from_ints(300, 200);
    let units = [fx.foe, creeps[0], creeps[1], fx.hero].map(wire_id);
    let mut targets = units.map(Target::Unit).to_vec();
    targets.extend([Target::None, Target::Pos(at)]);
    targets.push(Target::Vector { start: at, end });
    targets.push(Target::VectorUnit {
        unit: units[0],
        end,
    });
    targets
}

/// Has `hero`, with all its talents and upgrades, cast everything at everything with what is in `raised` of its book at
/// the Edda's rank, and fight in between.
fn play(hero: HeroId, raised: usize) {
    let mut fx = holds_edda(hero);
    // Not by order, which names a button: an ability may have one only while another is at work.
    let permit = fx.world.edda_permit(fx.hero, raised);
    let consumed = fx.world.consume_edda(permit.expect("an Edda to consume"));
    assert_eq!(consumed, Ok(()));
    let book = fx.world.abilities.get(fx.hero).expect("a book");
    assert!(book.edda_skill.is_some());
    let book = fx.world.abilities.get_mut(fx.hero).expect("a book");
    for slot in (0..TalentSlot::COUNT).filter_map(TalentSlot::new) {
        book.talents = book.talents.with(slot).expect("a talent slot");
    }
    grant_scepter(&mut fx.world, fx.hero);
    grant_shard(&mut fx.world, fx.hero);
    fx.world.wtf = true;
    // An order may be refused: not every ability takes every target.
    let give = |world: &mut World, seat: u8, order: Order| {
        let seat = SlotId::new(seat).expect("a seat");
        world.advance_checked(&[Command::unit(seat, None, order, QueueMode::Now, 0)]);
    };
    let own = |fx: &HeroTestFixture| {
        let view = fx.world.view(Team::Radiant);
        view.unit(wire_id(fx.hero))
            .map_or(0, |unit| unit.abilities.len())
    };
    for slot in (0..own(&fx) as u8).filter_map(AbilitySlot::new) {
        let creeps = [(Team::Dire, 80), (Team::Radiant, -80)].map(|(team, aside)| {
            spawn_creep(&mut fx.world, team, fx.mid + Vec2::from_ints(150, aside))
        });
        for target in targets(&fx, creeps) {
            refill(&mut fx);
            give(&mut fx.world, 0, Order::Cast { slot, target });
            fx.step(8);
        }
        let [foe, own] = [fx.foe, fx.hero].map(|unit| AttackTarget::Unit(wire_id(unit)));
        give(&mut fx.world, 0, Order::ToggleAuto { slot });
        give(&mut fx.world, 0, Order::Attack { target: foe });
        give(&mut fx.world, 1, Order::Attack { target: own });
        fx.step(35);
    }
}

/// Plays every ability the Edda can raise of each fourth hero, from the `first`.
fn play_each_fourth(first: usize) {
    let mut played = 0;
    for def in HEROES.iter().skip(first).step_by(4) {
        let fx = HeroTestFixture::new(def.id, 250);
        let book = fx.world.abilities.get(fx.hero).expect("a book");
        let mut groups = Vec::new();
        for (at, held) in book.slots.iter().enumerate() {
            let group = learn_group(held.id);
            if edda_can_upgrade(held.id) && !groups.contains(&group) {
                groups.push(group);
                play(def.id, at);
                played += 1;
            }
        }
    }
    assert!(played > 80, "only {played} abilities were played");
}

#[test]
fn all_the_edda_raises_is_cast_at_its_rank_of_the_heroes_from_the_first() {
    play_each_fourth(0);
}

#[test]
fn all_the_edda_raises_is_cast_at_its_rank_of_the_heroes_from_the_second() {
    play_each_fourth(1);
}

#[test]
fn all_the_edda_raises_is_cast_at_its_rank_of_the_heroes_from_the_third() {
    play_each_fourth(2);
}

#[test]
fn all_the_edda_raises_is_cast_at_its_rank_of_the_heroes_from_the_fourth() {
    play_each_fourth(3);
}

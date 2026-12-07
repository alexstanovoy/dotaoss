//! Internal engine-only unit tests for Shadow Fiend (`KEPT_INTERNAL`).
//! All behavioral Shadow Fiend tests live in `crates/bota_e2e/tests/heroes_d_k/fiend.rs`.

use bota_core::{MELEE_CREEP, ModifierKind, rules};
use bota_proto::{AbilityId, EventKind, Fixed, HeroId, Inflictor, SlotId, Target, Team, Vec2};

use super::support::{carries, cast, fiend_and_a_mark, hand_souls};
use crate::game::{UnitOrder, wire_id};

const REQUIEM_SLOT: u8 = 5;

/// 7.41f's torn resistance stays in the rules, out of 7.42's requiem: a requiem blow that carries
/// a tear (attached here as a test attaches retired content) tears it, 1 - (1 - own) * 1.05.
#[test]
fn a_requiem_blow_that_carries_a_tear_tears_magic_resistance_by_its_share() {
    let (mut world, fiend, _mark) = fiend_and_a_mark(1500);
    let foe = world.spawn_hero(
        Team::Dire,
        Vec2::from_ints(7000, 5000),
        SlotId(1),
        HeroId::SHADOW_FIEND,
    );
    world.settle();
    world.step();
    let own = world.stats.get(foe).expect("settled").magic_resist_bp;
    let fear = crate::game::Fear {
        first: 18,
        line: 18,
        most: 65,
        tear_pct: 5,
    };
    world.push_hit_with_effect(
        Some(fiend),
        foe,
        10,
        bota_proto::DamageKind::Magical,
        crate::game::HitEffect::Requiem {
            level: 0,
            fear,
            heal_pct: 0,
            line: None,
        },
        Some(Inflictor::Ability(AbilityId::REQUIEM)),
    );
    world.step();
    world.step();
    let torn = rules::NOMINAL_BP - (rules::NOMINAL_BP - own) * 105 / 100;
    assert_eq!(world.stats.get(foe).expect("settled").magic_resist_bp, torn);
    assert!(carries(&world, foe, ModifierKind::MagicBroken { pct: 0 }));
}

/// A Scepter requiem of twenty souls flies out and back through rings of foes and friends, a
/// hero among them, some frightened off where they stood and some brought down. Whom each line
/// burns, on which tick and in which order is pinned, as the order of the blows decides what
/// the fear, the deaths and the draws after them come to.
#[test]
fn a_crowded_scepter_requiem_burns_the_same_units_in_the_same_order_every_tick() {
    let (mut world, fiend, mark) = fiend_and_a_mark(400);
    assert!(world.grant_upgrade_on(fiend, bota_core::HeroUpgrade::Scepter));
    hand_souls(&mut world, fiend, 20);
    world.set_order(fiend, UnitOrder::Stand);
    let from = world.pos(fiend).expect("standing");
    let mut crowd = vec![mark];
    for (ring, reach) in [90, 260, 480, 730, 990, 1240].into_iter().enumerate() {
        for nth in 0..14 {
            let facing = bota_proto::Angle {
                brads: (nth * 65536 / 14 + ring as u32 * 1777) as u16,
            };
            let at = bota_core::point_ahead(from, facing, Fixed::from_int(reach));
            let side = if nth % 5 == 4 {
                Team::Radiant
            } else {
                Team::Dire
            };
            crowd.push(world.spawn_unit(&MELEE_CREEP, side, at));
        }
    }
    let hero_at = from + Vec2::from_ints(640, 90);
    crowd.push(world.spawn_hero(Team::Dire, hero_at, SlotId(1), HeroId::PUDGE));
    world.settle();
    for (nth, &unit) in crowd.iter().enumerate() {
        let hp = Fixed::from_int(if nth % 9 == 0 { 60 } else { 3000 });
        world.stats.get_mut(unit).expect("stats").max_hp = hp;
        world.health.get_mut(unit).expect("health").hp = hp;
        world.set_order(unit, UnitOrder::Stand);
    }
    world.step();

    let mut burns = crate::engine::Fnv::new();
    let mut count = 0;
    let mut events = cast(&mut world, REQUIEM_SLOT, Target::None);
    for tick in 0..240 {
        for event in &events {
            if let EventKind::Damaged {
                target,
                amount,
                inflictor: Some(Inflictor::Ability(AbilityId::REQUIEM)),
                ..
            } = event.kind()
            {
                let who = crowd
                    .iter()
                    .position(|&unit| wire_id(unit) == target)
                    .expect("only the crowd is burnt");
                burns.u32(tick);
                burns.u32(who as u32);
                burns.i32(amount);
                count += 1;
            }
        }
        events = world.step();
    }
    assert!(
        world
            .entities
            .iter()
            .all(|e| world.requiem_line.get(e).is_none()),
        "every line has flown out and back"
    );
    assert_eq!(
        (count, burns.done()),
        (360, 8_801_421_564_408_980_140),
        "who burns, when, in which order"
    );
}

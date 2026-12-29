//! Internal statistical RNG-uniformity and `Event::Fact` gold-award projection unit tests.
//! All behavioral bounty E2E tests live in `dotaoss_scenarios::contracts_economy`.

use dotaoss_core::{GoldRange, MELEE_CREEP, RANGED_CREEP, UnitDef};
use dotaoss_proto::{EntityId, EventKind, GoldWhy, Payment, SlotId, Team, Vec2};

use crate::game::perspective::visible_events;
use crate::game::{Event, EventVisibility, World};

use super::support::*;

fn one_kill(world: &mut World, def: &'static UnitDef, upgrades: u32) -> (i32, i32) {
    let killer = world.seats[0].unit.expect("seated");
    let (gold, xp) = (world.seats[0].gold, world.seats[0].xp);
    let prey = world.spawn_creep(def, Team::Dire, Vec2::from_ints(5050, 5000), 0, upgrades);
    world.settle();
    world.health.insert(prey, health(0));
    let mut events = Vec::new();
    world.bury(vec![(prey, Some(killer))], &mut events);
    let gained = world.seats[0].gold - gold;
    assert_eq!(paid(&events), Some(gained), "the event tells what was paid");
    (gained, world.seats[0].xp - xp)
}

fn spread(def: &'static UnitDef, upgrades: u32, kills: i32) -> (i32, i32, i32, i32) {
    let mut world = World::new(&crate::KITS);
    seat_hero(&mut world, 0, Team::Radiant, Vec2::from_ints(5000, 5000));
    let (mut low, mut high, mut sum, mut xp) = (i32::MAX, i32::MIN, 0, 0);
    for _ in 0..kills {
        world.seats[0].gold = 0;
        world.seats[0].xp = 0;
        world.seats[0].level = 1;
        let (gold, gained_xp) = one_kill(&mut world, def, upgrades);
        low = low.min(gold);
        high = high.max(gold);
        sum += gold;
        xp = gained_xp;
    }
    (low, high, sum * 100 / kills, xp)
}

#[test]
fn creep_gold_is_drawn_evenly_from_its_range_every_kill() {
    let cases: [(&UnitDef, u32, GoldRange, i32); 4] = [
        (&MELEE_CREEP, 0, GoldRange::new(34, 39), 57),
        (&RANGED_CREEP, 0, GoldRange::new(43, 52), 69),
        (&MELEE_CREEP, 2, GoldRange::new(36, 41), 57),
        (&RANGED_CREEP, 2, GoldRange::new(49, 58), 85),
    ];
    for (def, upgrades, range, xp) in cases {
        let (low, high, mean, gained_xp) = spread(def, upgrades, 20_000);
        let label = format!("{:?} after {upgrades} upgrades", def.kind);
        assert_eq!((low, high), (range.min, range.max), "{label}: every end");
        let expected = (range.min + range.max) * 50;
        let leeway = 3 * (range.max - range.min) / 2;
        assert!(
            (mean - expected).abs() <= leeway,
            "{label}: mean {mean} against {expected} hundredths"
        );
        assert_eq!(gained_xp, xp, "{label}: experience");
    }
}

#[test]
fn death_gold_awards_disclose_each_recipients_income_only_to_its_own_side() {
    let make_paid = |slot, team, amount, source_told_to| Event::Fact {
        kind: EventKind::Paid {
            to: SlotId::new(slot).expect("slot fits"),
            team,
            payment: Payment::Gold {
                amount,
                gross: amount,
                why: GoldWhy::FlagbearerBonus,
            },
            from: Some(EntityId::new(9, 1)),
        },
        visible_to: EventVisibility::OneTeam(team),
        gold_hidden_from: None,
        source_told_to,
    };
    let events = vec![
        make_paid(0, Team::Radiant, 45, EventVisibility::Everyone),
        make_paid(2, Team::Radiant, 45, EventVisibility::OneTeam(Team::Dire)),
        make_paid(1, Team::Dire, 40, EventVisibility::Everyone),
    ];
    assert_eq!(visible_events(&events, None).len(), 3);
    let radiant = visible_events(&events, Some(Team::Radiant));
    assert_eq!(radiant.len(), 2);
    assert!(matches!(
        &radiant[0],
        EventKind::Paid {
            to,
            team: Team::Radiant,
            payment: Payment::Gold { amount: 45, .. },
            from: Some(_)
        } if *to == SlotId::of::<0>()
    ));
    assert!(matches!(
        &radiant[1],
        EventKind::Paid {
            to,
            team: Team::Radiant,
            payment: Payment::Gold { amount: 45, .. },
            from: None
        } if *to == SlotId::of::<2>()
    ));
    let dire = visible_events(&events, Some(Team::Dire));
    assert_eq!(dire.len(), 1);
    assert!(matches!(
        &dire[0],
        EventKind::Paid {
            to,
            team: Team::Dire,
            payment: Payment::Gold { amount: 40, .. },
            from: Some(_)
        } if *to == SlotId::of::<1>()
    ));
}

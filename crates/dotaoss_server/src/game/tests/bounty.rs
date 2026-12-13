//! Internal statistical RNG-uniformity and `Event::Fact` gold-award projection unit tests.
//! All behavioral bounty E2E tests live in `dotaoss_scenarios::contracts_economy`.

use dotaoss_core::{GoldRange, MELEE_CREEP, RANGED_CREEP, UnitDef};
use dotaoss_proto::{EntityId, EventKind, GoldAward, GoldAwardKind, SlotId, Team, Vec2};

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
    let mut world = World::new();
    seat_hero(&mut world, 0, Team::Radiant, Vec2::from_ints(5000, 5000));
    let (mut low, mut high, mut sum, mut xp) = (i32::MAX, i32::MIN, 0, 0);
    for _ in 0..kills {
        world.seats[0].gold = 0;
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
    let receipt = |slot, team, amount| GoldAward {
        recipient: SlotId(slot),
        team,
        kind: GoldAwardKind::FlagbearerBonus,
        amount,
        gross: amount,
    };
    let receipts = vec![
        receipt(0, Team::Radiant, 45),
        receipt(2, Team::Radiant, 45),
        receipt(1, Team::Dire, 40),
    ];
    let event = Event::Fact {
        kind: EventKind::Died {
            credited_hero: None,
            unit: EntityId {
                idx: 9,
                generation: 1,
            },
            killer: None,
            denied: false,
            gold: 0,
            bounty: Some(82),
            assists: 0,
            awards: Some(Box::new(receipts.clone())),
            bounty_gross: None,
        },
        visible_to: EventVisibility::Everyone,
        gold_hidden_from: Some(Team::Dire),
        source_told_to: EventVisibility::Everyone,
    };
    for (viewing, expected, bounty) in [
        (None, receipts.as_slice(), Some(82)),
        (Some(Team::Radiant), &receipts[..2], Some(82)),
        (Some(Team::Dire), &receipts[2..], None),
    ] {
        let told = visible_events(std::slice::from_ref(&event), viewing);
        let EventKind::Died {
            awards,
            bounty: actual,
            ..
        } = &told[0]
        else {
            panic!("death")
        };
        assert_eq!(*actual, bounty);
        assert_eq!(awards.as_deref().map(Vec::as_slice), Some(expected));
    }
    let only_radiant = Event::Fact {
        kind: EventKind::Died {
            credited_hero: None,
            unit: EntityId {
                idx: 9,
                generation: 1,
            },
            killer: None,
            denied: false,
            gold: 0,
            bounty: Some(0),
            assists: 0,
            awards: Some(Box::new(receipts[..2].to_vec())),
            bounty_gross: None,
        },
        gold_hidden_from: None,
        visible_to: event.visible_to(),
        source_told_to: event.source_told_to(),
    };
    let told = visible_events(std::slice::from_ref(&only_radiant), Some(Team::Dire));
    assert!(matches!(
        &told[0],
        EventKind::Died {
            bounty: Some(0),
            awards: None,
            ..
        }
    ));
    let mut unseen = only_radiant;
    unseen.tell_to(EventVisibility::Nobody);
    let own = visible_events(std::slice::from_ref(&unseen), Some(Team::Radiant));
    assert!(matches!(
        &own[0],
        EventKind::Died { killer: None, awards: Some(awards), .. } if awards.len() == 2
    ));
    assert!(visible_events(&[unseen], Some(Team::Dire)).is_empty());
}

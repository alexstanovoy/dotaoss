//! What a lane creep's fall pays: a fresh draw from its gold range every
//! kill, the range raised by the upgrades it spawned after, and a
//! flagbearer's bonus to the heroes around it.

use bota_core::{
    FLAGBEARER_CREEP, GoldRange, MELEE_CREEP, NeutralKind, RANGED_CREEP, UnitDef, rules,
};

use crate::game::Entity;
use crate::game::World;
use crate::game::perspective::visible_events;
use bota_proto::{EventKind, Team, Vec2};

use super::support::*;

/// Kills one creep of a kind after so many upgrades with a seated Radiant
/// hero standing beside it, and answers the gold and experience it paid.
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

/// The lowest, highest and mean gold of many kills, the mean in hundredths.
fn spread(def: &'static UnitDef, upgrades: u32, kills: i32) -> (i32, i32, i32, i32) {
    let mut world = World::new();
    seat_hero(&mut world, 0, Team::Radiant, Vec2::from_ints(5000, 5000));
    let (mut low, mut high, mut sum, mut xp) = (i32::MAX, i32::MIN, 0, 0);
    for _ in 0..kills {
        // Keep room in the purse for every draw of the bounty.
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
    // 7.41: melee 34-39 (mean 36.5), ranged 43-52 (mean 47.5); two upgrade
    // intervals move both ends, melee by 1 and ranged by 3 each, and add
    // 8 experience each to a ranged creep alone.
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
        // Over 20 000 draws the mean wanders a hundredth or two; a range
        // paid at a rounded midpoint or drawn with a bias is off by tens.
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
fn a_fallen_flagbearer_pays_its_bonus_to_the_heroes_around_it_and_the_killer() {
    let mut world = World::new();
    let at = Vec2::from_ints(5000, 5000);
    let killer = seat_hero(&mut world, 0, Team::Radiant, Vec2::from_ints(3000, 5000));
    seat_hero(&mut world, 1, Team::Radiant, Vec2::from_ints(6400, 5000));
    seat_hero(&mut world, 2, Team::Radiant, Vec2::from_ints(6600, 5000));
    seat_hero(&mut world, 3, Team::Dire, Vec2::from_ints(5100, 5000));
    let flag = world.spawn_creep(&FLAGBEARER_CREEP, Team::Dire, at, 0, 0);
    world.settle();
    let bonus = world.bounty.get(flag).expect("it pays").bonus;
    let range = rules::MELEE_CREEP_BOUNTY;
    assert!(
        (rules::FLAGBEARER_BONUS_GOLD + range.min..=rules::FLAGBEARER_BONUS_GOLD + range.max)
            .contains(&bonus),
        "ten and one draw of its own range: {bonus}"
    );
    world.health.insert(flag, health(0));
    let mut events = Vec::new();
    world.bury(vec![(flag, Some(killer))], &mut events);
    let gold: Vec<i32> = world.seats.iter().map(|seat| seat.gold).collect();
    let kill = gold[0] - bonus;
    assert!(
        (range.min..=range.max).contains(&kill),
        "the killer, 2000 away, gets its own draw and the bonus: {gold:?}"
    );
    assert_eq!(paid(&events), Some(gold[0]), "the event tells both");
    assert_eq!(gold[1], bonus, "an ally within 1500 gets the bonus");
    assert_eq!(gold[2], 0, "one 1600 away gets nothing");
    assert_eq!(gold[3], 0, "nor does its own side");
    assert_eq!(world.seats[0].xp, 0, "experience stays with who stood near");
}

#[test]
fn a_denied_flagbearer_pays_nobody() {
    let mut world = World::new();
    let at = Vec2::from_ints(5000, 5000);
    seat_hero(&mut world, 0, Team::Radiant, Vec2::from_ints(5200, 5000));
    let denier = seat_hero(&mut world, 1, Team::Dire, Vec2::from_ints(5100, 5000));
    let flag = world.spawn_creep(&FLAGBEARER_CREEP, Team::Dire, at, 0, 0);
    world.settle();
    world.health.insert(flag, health(0));
    let mut events = Vec::new();
    world.bury(vec![(flag, Some(denier))], &mut events);
    assert_eq!(paid(&events), Some(0));
    assert_eq!([world.seats[0].gold, world.seats[1].gold], [0, 0]);
    assert_eq!(
        world.seats[0].xp,
        rules::FLAGBEARER_XP * rules::DENIED_XP_PCT / 100,
        "the other side still learns half"
    );
}

#[test]
fn a_fallen_neutrals_team_bounty_pays_the_side_that_brought_it_down() {
    // A neutral's team bounty (Roshan's 135 to each hero of the killing
    // side, Liquipedia, *Roshan*) goes to the side that brought it down:
    // no camp creep carries one, so a kobold is given Roshan's.
    let mut world = World::new();
    let killer = seat_hero(&mut world, 0, Team::Radiant, Vec2::from_ints(5000, 5000));
    seat_hero(&mut world, 1, Team::Radiant, Vec2::from_ints(12000, 12000));
    seat_hero(&mut world, 2, Team::Dire, Vec2::from_ints(5200, 5000));
    let prey = world.spawn_neutral(NeutralKind::Kobold, Vec2::from_ints(5100, 5000), 0, 0);
    let team = 135;
    world.bounty.get_mut(prey).expect("a kobold pays").team = team;
    let range = world.bounty.get(prey).expect("a kobold pays").gold;
    world.settle();
    world.health.insert(prey, health(0));
    let mut events = Vec::new();
    world.bury(vec![(prey, Some(killer))], &mut events);
    let gold: Vec<i32> = world.seats.iter().map(|seat| seat.gold).collect();
    assert!(
        (range.min..=range.max).contains(&(gold[0] - team)),
        "the killer: its last hit and the team bounty: {gold:?}"
    );
    assert_eq!(
        gold[1], team,
        "an ally anywhere on the map: the team bounty"
    );
    assert_eq!(gold[2], 0, "the other side: nothing");
    assert_eq!(paid(&events), Some(gold[0]), "the event tells the killer's");
}

/// Buries `prey` at zero health under `killer` and answers the gold each
/// audience is told: the earner's side, the other side, a full-world stream.
fn told_gold(world: &mut World, prey: Entity, killer: Entity) -> (i32, [Option<Option<i32>>; 3]) {
    world.settle();
    world.health.insert(prey, health(0));
    let mut events = Vec::new();
    world.bury(vec![(prey, Some(killer))], &mut events);
    let earned = paid(&events).expect("a death is told");
    assert!(earned > 0);
    let told = |side| {
        visible_events(&events, side)
            .into_iter()
            .find_map(|kind| match kind {
                EventKind::Died { bounty, .. } => Some(bounty),
                _ => None,
            })
    };
    (
        earned,
        [Some(Team::Radiant), Some(Team::Dire), None].map(told),
    )
}

#[test]
fn a_creep_kills_gold_is_told_only_to_the_side_that_earned_it() {
    let mut world = World::new();
    let killer = seat_hero(&mut world, 0, Team::Radiant, Vec2::from_ints(5000, 5000));
    seat_hero(&mut world, 1, Team::Dire, Vec2::from_ints(5100, 5000));
    let prey = world.spawn_creep(&MELEE_CREEP, Team::Dire, Vec2::from_ints(5050, 5000), 0, 0);
    let (earned, told) = told_gold(&mut world, prey, killer);
    assert_eq!(
        told,
        [Some(Some(earned)), Some(None), Some(Some(earned))],
        "told to the side that earned it and the whole map, withheld from the other"
    );
}

#[test]
fn a_hero_kills_gold_is_public() {
    let mut world = World::new();
    let killer = seat_hero(&mut world, 0, Team::Radiant, Vec2::from_ints(5000, 5000));
    let prey = seat_hero(&mut world, 1, Team::Dire, Vec2::from_ints(5100, 5000));
    let (earned, told) = told_gold(&mut world, prey, killer);
    assert_eq!(told, [Some(Some(earned)); 3]);
}

/// Buries a Dire creep worth exactly `bounty` under a Radiant hero whose purse has `room` left
/// and answers the events told, the hero's gold change and the creep's handle.
fn kill_with_room_in_the_purse(room: i32, bounty: i32) -> (Vec<crate::game::Event>, i32) {
    let mut world = World::new();
    let killer = seat_hero(&mut world, 0, Team::Radiant, Vec2::from_ints(5000, 5000));
    seat_hero(&mut world, 1, Team::Dire, Vec2::from_ints(5100, 5000));
    let prey = world.spawn_creep(&MELEE_CREEP, Team::Dire, Vec2::from_ints(5050, 5000), 0, 0);
    world.settle();
    world
        .bounty
        .get_mut(prey)
        .expect("a creep has a bounty")
        .gold = GoldRange::exactly(bounty);
    world.seats[0].gold = rules::MAX_HELD_GOLD - room;
    world.seats[0].net_worth = world.seats[0].gold;
    world.health.insert(prey, health(0));
    let mut events = Vec::new();
    world.bury(vec![(prey, Some(killer))], &mut events);
    let taken = world.seats[0].gold - (rules::MAX_HELD_GOLD - room);
    (events, taken)
}

/// What a viewer is told of a death's gold: what the purse took and what it was worth.
fn told_pay(events: &[crate::game::Event], viewing: Option<Team>) -> (Option<i32>, Option<u16>) {
    visible_events(events, viewing)
        .into_iter()
        .find_map(|kind| match kind {
            EventKind::Died {
                bounty,
                bounty_gross,
                ..
            } => Some((bounty, bounty_gross)),
            _ => None,
        })
        .expect("a death is told")
}

#[test]
fn a_full_purse_takes_none_of_a_bounty_and_the_death_tells_what_it_was_worth() {
    let (events, taken) = kill_with_room_in_the_purse(0, 40);
    assert_eq!(taken, 0, "the purse is full");
    assert_eq!(told_pay(&events, Some(Team::Radiant)), (Some(0), Some(40)));
}

#[test]
fn a_purse_with_less_room_than_the_bounty_takes_the_room_and_tells_the_whole_bounty() {
    let (events, taken) = kill_with_room_in_the_purse(15, 40);
    assert_eq!(taken, 15);
    assert_eq!(told_pay(&events, Some(Team::Radiant)), (Some(15), Some(40)));
}

#[test]
fn a_purse_with_room_tells_the_gross_bounty_as_the_paid_one() {
    let (events, taken) = kill_with_room_in_the_purse(500, 40);
    assert_eq!(taken, 40);
    assert_eq!(told_pay(&events, Some(Team::Radiant)), (Some(40), Some(40)));
}

#[test]
fn the_gross_bounty_of_a_creep_is_withheld_from_the_side_that_did_not_earn_it() {
    let (events, _) = kill_with_room_in_the_purse(0, 40);
    assert_eq!(told_pay(&events, Some(Team::Dire)), (None, None));
    assert_eq!(told_pay(&events, None), (Some(0), Some(40)), "a full view");
}

#[test]
fn a_full_purse_is_told_what_each_component_of_a_flagbearers_fall_was_worth() {
    use bota_proto::{GoldAward, GoldAwardKind, SlotId};
    let mut world = World::new();
    let at = Vec2::from_ints(5000, 5000);
    let killer = seat_hero(&mut world, 0, Team::Radiant, at);
    seat_hero(&mut world, 1, Team::Dire, at);
    let flag = world.spawn_creep(&FLAGBEARER_CREEP, Team::Dire, at, 0, 0);
    world.settle();
    let promised = world.bounty.get(flag).expect("flag bounty").bonus;
    world.bounty.get_mut(flag).expect("a bounty").gold = GoldRange::exactly(40);
    world.seats[0].gold = rules::MAX_HELD_GOLD;
    world.seats[0].net_worth = rules::MAX_HELD_GOLD;
    world.health.insert(flag, health(0));
    let mut events = Vec::new();
    world.bury(vec![(flag, Some(killer))], &mut events);
    let own = visible_events(&events, Some(Team::Radiant));
    let awards = own
        .iter()
        .find_map(|event| match event {
            EventKind::Died { awards, .. } => awards.as_deref().cloned(),
            _ => None,
        })
        .expect("the earning side is told its awards");
    let award = |kind, gross| GoldAward {
        recipient: SlotId(0),
        team: Team::Radiant,
        kind,
        amount: 0,
        gross,
    };
    assert_eq!(
        awards,
        [
            award(GoldAwardKind::KillBounty, 40),
            award(GoldAwardKind::FlagbearerBonus, promised),
        ]
    );
}

#[test]
fn flagbearer_income_requires_player_kill_and_stays_private_to_earning_side() {
    // 7.42a: non-player kills (none, unowned lane creep, neutral) award 0 Flagbearer bonus gold.
    for killer_side in [None, Some(Team::Radiant), Some(Team::Neutral)] {
        let mut world = World::new();
        let at = Vec2::from_ints(5000, 5000);
        seat_hero(&mut world, 0, Team::Radiant, at);
        seat_hero(&mut world, 1, Team::Dire, at);
        let flag = world.spawn_creep(&FLAGBEARER_CREEP, Team::Dire, at, 0, 0);
        let killer = killer_side.map(|team| world.spawn_creep(&MELEE_CREEP, team, at, 0, 0));
        world.settle();
        let before = world.seats[0].gold;
        world.health.insert(flag, health(0));
        let mut events = Vec::new();
        world.bury(vec![(flag, killer)], &mut events);
        assert_eq!(
            world.seats[0].gold - before,
            0,
            "non-player kill {killer_side:?} awards no Flagbearer bonus"
        );
    }

    // Player-controlled unit kill awards Flagbearer bonus privately to the earning side.
    let mut world = World::new();
    let at = Vec2::from_ints(5000, 5000);
    seat_hero(&mut world, 0, Team::Radiant, at);
    seat_hero(&mut world, 1, Team::Dire, at);
    let flag = world.spawn_creep(&FLAGBEARER_CREEP, Team::Dire, at, 0, 0);
    let summon = world.spawn_creep(&MELEE_CREEP, Team::Radiant, at, 0, 0);
    world.owner.insert(summon, bota_proto::SlotId(0));
    world.settle();
    let promised = world.bounty.get(flag).expect("flag bounty").bonus;
    let before = world.seats[0].gold;
    world.health.insert(flag, health(0));
    let mut events = Vec::new();
    world.bury(vec![(flag, Some(summon))], &mut events);
    assert!(world.seats[0].gold - before >= promised);
    let told = visible_events(&events, Some(Team::Dire));
    assert!(
        told.iter().any(|event| matches!(
            event,
            EventKind::Died {
                bounty: None,
                awards: None,
                ..
            }
        )),
        "private income hidden from Dire: {told:?}"
    );
    let own = visible_events(&events, Some(Team::Radiant));
    assert!(own.iter().any(|event| matches!(event,
        EventKind::Died { awards: Some(awards), .. }
            if awards.iter().any(|a| a.amount == promised))));
}

#[test]
fn death_gold_awards_disclose_each_recipients_income_only_to_its_own_side() {
    use crate::game::{Event, EventVisibility};
    use bota_proto::{EntityId, GoldAward, GoldAwardKind, SlotId};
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
    assert_disclosed_awards(&event, &receipts);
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
    assert!(
        matches!(
            &told[0],
            EventKind::Died {
                bounty: Some(0),
                awards: None,
                ..
            }
        ),
        "award privacy does not depend on the legacy bounty's disclosure marker"
    );
    let mut unseen = only_radiant;
    unseen.tell_to(EventVisibility::Nobody);
    let own = visible_events(std::slice::from_ref(&unseen), Some(Team::Radiant));
    assert!(
        matches!(&own[0], EventKind::Died { killer: None, awards: Some(awards), .. }
        if awards.len() == 2),
        "recipients learn their income even without sight of the death"
    );
    assert!(visible_events(&[unseen], Some(Team::Dire)).is_empty());
}

fn assert_disclosed_awards(event: &crate::game::Event, receipts: &[bota_proto::GoldAward]) {
    for (viewing, expected, bounty) in [
        (None, receipts, Some(82)),
        (Some(Team::Radiant), &receipts[..2], Some(82)),
        (Some(Team::Dire), &receipts[2..], None),
    ] {
        let told = visible_events(std::slice::from_ref(event), viewing);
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
}

fn reliable_gold(seat: &crate::game::Seat) -> i32 {
    seat.gold - seat.unreliable_gold()
}

#[test]
fn first_blood_and_assist_pay_only_unreliable_gold() {
    use crate::game::GoldPool;
    let mut world = World::new();
    let at = Vec2::from_ints(5000, 5000);
    let killer = seat_hero(&mut world, 0, Team::Radiant, at);
    let assist = seat_hero(&mut world, 1, Team::Radiant, at + Vec2::from_ints(0, 300));
    let victim = seat_hero(&mut world, 2, Team::Dire, at + Vec2::from_ints(300, 0));
    for seat in &mut world.seats {
        seat.earn_gold(500, GoldPool::Reliable);
    }
    let before = [0, 1].map(|i| world.seats[i].unreliable_gold());
    world.settle();
    world.perform_instant_attack(crate::game::InstantAttackSpec::with_procs(assist, victim));
    world.step();
    world.kill_by_hp_removal(killer, victim);
    assert!(world.first_blood_claimed);
    assert_eq!(world.seats[1].assists, 1);
    for (index, old) in before.into_iter().enumerate() {
        let seat = &world.seats[index];
        assert_eq!(reliable_gold(seat), 500);
        assert!(seat.unreliable_gold() > old);
    }
}

#[test]
fn tower_roshan_and_courier_pay_only_unreliable_gold_to_killer_and_ally() {
    use crate::game::GoldPool;
    for def in [
        bota_core::tower_def(1),
        &bota_core::ROSHAN,
        &bota_core::COURIER,
    ] {
        let mut world = World::new();
        let at = Vec2::from_ints(5000, 5000);
        let killer = seat_hero(&mut world, 0, Team::Radiant, at);
        seat_hero(&mut world, 1, Team::Radiant, at + Vec2::from_ints(0, 300));
        for seat in &mut world.seats {
            seat.earn_gold(500, GoldPool::Reliable);
        }
        let before = [0, 1].map(|i| world.seats[i].unreliable_gold());
        let team = if def.kind == bota_proto::UnitKind::Roshan {
            Team::Neutral
        } else {
            Team::Dire
        };
        let victim = world.spawn_unit(def, team, at + Vec2::from_ints(300, 0));
        let team_bounty = world.bounty.get(victim).expect("team bounty").team;
        assert!(
            team_bounty > 0,
            "{:?} must have a positive team award",
            def.kind
        );
        world.settle();
        world.kill_by_hp_removal(killer, victim);
        for (index, old) in before.into_iter().enumerate() {
            let seat = &world.seats[index];
            assert_eq!(reliable_gold(seat), 500, "{:?}", def.kind);
            assert!(
                seat.unreliable_gold() - old >= team_bounty,
                "{:?}",
                def.kind
            );
        }
    }
}

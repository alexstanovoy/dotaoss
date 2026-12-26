//! Legacy non-VScript coverage preserved from the previous suite: the Ability Draft kit/draft pool,
//! and Persuasion creep gold/XP accounting. These scenarios use fog of war, Ability Draft,
//! buildings or gold, which the live VScript oracle (`dota_all_vision 1`, fixed hero kits) cannot
//! replay, so they run in dotaoss only.

use dotaoss_core::NeutralKind;
use dotaoss_proto::game_limits::MAX_ABILITY_SLOTS;
use dotaoss_proto::{AbilityId as Ab, ControlKind, DamageKind, HeroId, ItemId, SlotId, Team};
use dotaoss_scenarios::helpers::vs_pudge;
use dotaoss_testkit::{DurationExt, SeatHandle, TestServer, UnitHandle, arena_east, east};

fn chen(dx: i32, lvl: u8, skills: &[(Ab, u8)]) -> (TestServer, [SeatHandle; 2]) {
    vs_pudge(HeroId::CHEN, dx, lvl, skills)
}

fn persuade(s: &mut TestServer, chen: SeatHandle, target: UnitHandle) {
    s.hero(chen)
        .refresh_hero(true, true)
        .cast_on(Ab::HOLY_PERSUASION, target)
        .until_cast();
    assert_eq!(s.unit_view(target).team, Team::Radiant);
}

#[test]
fn chen_kit_follows_the_6997_slots_and_draft_pool() {
    let (s, [c, _]) = chen(400, 1, &[]);
    let bar = [
        Ab::PENITENCE,
        Ab::HOLY_PERSUASION,
        Ab::DIVINE_FAVOR,
        Ab::ZEALOT,
        Ab::HAND_OF_GOD,
    ];
    assert_eq!(&s.view(c).ability_bar()[..5], &bar);
    assert_eq!(s.view(c).ability_level(Ab::ZEALOT), Some(1));
    let pool = dotaoss_core::draftable_kit(HeroId::CHEN).unwrap();
    assert_eq!(
        pool.basics,
        [Ab::PENITENCE, Ab::DIVINE_FAVOR, Ab::HOLY_PERSUASION]
    );
    assert_eq!(pool.ultimate, Ab::HAND_OF_GOD);
    assert!(dotaoss_core::is_hero_innate(Ab::ZEALOT));
}

#[test]
fn rank_four_persuasion_takes_the_same_centaur_like_the_b17_control() {
    let (mut s, [c, _]) = chen(520, 1, &[(Ab::HOLY_PERSUASION, 4)]);
    let centaur = s.spawn_demo_neutral_at(c, NeutralKind::CentaurKhan, arena_east(220));
    assert_eq!(s.unit_view(centaur).max_hp, 1100);
    let (mana0, unrel0, xp0) = (
        s.unit_view(centaur).mana,
        s.player(c).unreliable_gold().unwrap(),
        s.player(c).xp(),
    );

    persuade(&mut s, c, centaur);
    let cv = s.unit_view(centaur);
    assert_eq!(
        (cv.owner, cv.max_hp, cv.hp, cv.mana),
        (
            Some(SlotId::new(c.index() as u8).expect("slot")),
            450,
            450,
            mana0
        )
    );
    assert_eq!(s.player(c).xp(), xp0);
    assert!(s.player(c).unreliable_gold().unwrap() > unrel0);
    assert!(
        cv.abilities.iter().any(|a| a.id == Ab::ANOINT) && cv.abilities.len() <= MAX_ABILITY_SLOTS
    );
}

#[test]
fn a_persuaded_centaur_pays_its_creep_gold_and_withholds_chens_xp_share() {
    for persuaded in [true, false] {
        // The foe stands west of the Large camp's spawn box east of the arena, or it never spawns.
        let (mut s, [c, foe]) = chen(250, 7, &[(Ab::HOLY_PERSUASION, 4)]);
        s.hero(c).control(c, ControlKind::Disarm, 60.s());
        s.hero(foe).items(&[ItemId::RAPIER; 2]);
        s.start_game();
        let (centaur, cpos) = s.spawn_camp_neutral(c, NeutralKind::CentaurKhan);
        s.hero(c).at(east(cpos, -220)).hold();
        s.hero(foe).at(east(cpos, 1500)).hold();
        if persuaded {
            persuade(&mut s, c, centaur);
        }
        s.hero(foe).at(east(cpos, 100)).hold();
        if persuaded {
            s.set_unit_hp(centaur, 50);
        } else {
            s.hero(foe).damage_on(centaur, 1000, DamageKind::Pure);
        }
        let start = s.game_time();
        let (g0, cxp0, fxp0) = (
            s.player(foe).unreliable_gold().unwrap(),
            s.player(c).xp(),
            s.player(foe).xp(),
        );
        s.hero(foe).attack(centaur);
        s.wait_gone(centaur);
        let (paid, fxp, cxp) = (
            s.player(foe).unreliable_gold().unwrap() - g0,
            s.player(foe).xp() - fxp0,
            s.player(c).xp() - cxp0,
        );
        // Centaur Conqueror pays 49..54 unreliable gold. Halve its 90 XP,
        // subtracting the passive XP shared by both heroes (first at 1s, then every 1.2s).
        assert!((49..=54).contains(&paid));
        let passive = if persuaded { cxp } else { cxp - 45 };
        assert_eq!(fxp, 45 + passive);
        let elapsed = (s.game_time() - start).as_nanos();
        let period = 1_200_000_000;
        assert!(((elapsed / period) as i32..=elapsed.div_ceil(period) as i32).contains(&passive));
    }
}
